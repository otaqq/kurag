"""kurag-renderer: the HTML of a page after its JavaScript ran, for kurag-sync's web sources (`render`, `renderer`).

    GET /render?url=<page>&engine=lightpanda|chromium   -> 200 the rendered HTML
                                                           X-Render-Status (the page's own HTTP status),
                                                           X-Render-Url (where it ended), X-Render-Engine
                                                         502 the page answered 4xx/5xx, or did not render (text: why)
                                                         400 a bad request
    GET /health

Engines: lightpanda (a light headless browser of its own, reached on its CDP server at LIGHTPANDA_CDP, e.g.
ws://lightpanda:9222) and chromium (Playwright's Chromium, started for each page). kurag-sync tries renderers in the
order its source lists them, so the usual list is lightpanda first and chromium for what Lightpanda cannot render.

The page is loaded until its load event, then given up to SETTLE_MS more for its network to go quiet (the scripts'
requests). At most MAX_PAGES pages render at once; more wait.

This service fetches any http(s) URL it is given, from where it runs: publish it only to kurag-sync (localhost or a
private network), never to a network others reach.

Settings (environment): LISTEN (default 0.0.0.0:9680), LIGHTPANDA_CDP, TIMEOUT_MS (30000, per page), SETTLE_MS (2000),
MAX_PAGES (2), USER_AGENT (default: the browser's own).
"""
import os
import sys
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from playwright.sync_api import Error as PlaywrightError
from playwright.sync_api import sync_playwright

LIGHTPANDA = os.environ.get("LIGHTPANDA_CDP", "")
TIMEOUT_MS = int(os.environ.get("TIMEOUT_MS", "30000"))
SETTLE_MS = int(os.environ.get("SETTLE_MS", "2000"))
USER_AGENT = os.environ.get("USER_AGENT") or None
PAGES = threading.BoundedSemaphore(int(os.environ.get("MAX_PAGES", "2")))


class Failed(Exception):
    """The page did not render, or answered 4xx/5xx."""


def render(url: str, engine: str) -> tuple[int, str, str]:
    """(the page's HTTP status, the URL it ended at, its HTML after the scripts ran)."""
    with sync_playwright() as pw:
        if engine == "lightpanda":
            if not LIGHTPANDA:
                raise Failed("LIGHTPANDA_CDP is not set")
            browser = pw.chromium.connect_over_cdp(LIGHTPANDA, timeout=TIMEOUT_MS)
        elif engine == "chromium":
            # /dev/shm is small in containers
            browser = pw.chromium.launch(args=["--disable-dev-shm-usage"])
        else:
            raise ValueError(f"engine is lightpanda or chromium, not {engine!r}")
        try:
            context = browser.new_context(user_agent=USER_AGENT) if USER_AGENT else browser.new_context()
            try:
                page = context.new_page()
                response = page.goto(url, wait_until="load", timeout=TIMEOUT_MS)
                try:
                    page.wait_for_load_state("networkidle", timeout=SETTLE_MS)
                except PlaywrightError:
                    pass  # still busy (polling, ads): what is there by now
                status = response.status if response else 0
                if status >= 400:
                    raise Failed(f"HTTP {status}")
                return status, page.url, page.content()
            finally:
                context.close()
        finally:
            browser.close()


class Handler(BaseHTTPRequestHandler):
    def send(self, code: int, body: bytes, kind: str = "text/plain; charset=utf-8", headers=()) -> None:
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for k, v in headers:
            # no line breaks: a value must not become another header
            self.send_header(k, v.replace("\r", "").replace("\n", ""))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        parts = urllib.parse.urlsplit(self.path)
        if parts.path == "/health":
            return self.send(200, b"ok\n")
        if parts.path != "/render":
            return self.send(404, b"not found\n")
        q = urllib.parse.parse_qs(parts.query)
        url = (q.get("url") or [""])[0]
        engine = (q.get("engine") or ["chromium"])[0]
        if not url.startswith(("http://", "https://")):
            return self.send(400, b"url must be http(s)\n")
        with PAGES:
            try:
                status, final, html = render(url, engine)
            except ValueError as e:
                return self.send(400, f"{e}\n".encode())
            except (Failed, PlaywrightError) as e:
                why = str(e).splitlines()[0] if str(e) else type(e).__name__
                print(f"{engine} {url}: {why}", file=sys.stderr, flush=True)
                return self.send(502, f"{why}\n".encode())
        print(f"{engine} {url}: HTTP {status}, {len(html)} chars", file=sys.stderr, flush=True)
        self.send(200, html.encode(), "text/html; charset=utf-8",
                  [("X-Render-Status", str(status)), ("X-Render-Url", final), ("X-Render-Engine", engine)])

    def log_message(self, *args) -> None:  # one line per page is printed above
        pass


def main() -> None:
    host, port = os.environ.get("LISTEN", "0.0.0.0:9680").rsplit(":", 1)
    server = ThreadingHTTPServer((host, int(port)), Handler)
    print(f"kurag-renderer on {host}:{port}, lightpanda {LIGHTPANDA or 'not set'}", file=sys.stderr, flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
