"""A page whose only text comes from a script, rendered by each engine; and a 404 that must fail.

    docker network create kr-test
    docker run -d --name kr-lightpanda --network kr-test lightpanda/browser:1.0.5
    docker run --rm --name kr-renderer --network kr-test -e LIGHTPANDA_CDP=ws://kr-lightpanda:9222 \
      -e TEST_HOST=kr-renderer --entrypoint python3 kurag-renderer test_render.py

TEST_HOST is how the engines reach this test's own page server (Lightpanda is another container). ENGINES (default
"chromium lightpanda", only the ones with LIGHTPANDA_CDP set) picks the engines.
"""
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import server

PAGE = b"""<!doctype html><html><head><title>t</title></head><body><p id="t"></p>
<script>document.getElementById("t").textContent = "rendered by a script: " + (6 * 7);</script></body></html>"""


class Pages(BaseHTTPRequestHandler):
    def do_GET(self):
        code, body = (200, PAGE) if self.path == "/" else (404, b"no")
        self.send_response(code)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def main() -> int:
    httpd = ThreadingHTTPServer(("0.0.0.0", 8765), Pages)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    base = f"http://{os.environ.get('TEST_HOST', '127.0.0.1')}:8765"
    engines = os.environ.get("ENGINES", "chromium lightpanda").split()
    if not server.LIGHTPANDA:
        engines = [e for e in engines if e != "lightpanda"]
    bad = 0
    for engine in engines:
        status, _, html = server.render(base + "/", engine)
        ok = status == 200 and "rendered by a script: 42" in html
        print(f"{engine}: page {'ok' if ok else 'NOT rendered'} (HTTP {status}, {len(html)} chars)")
        bad += not ok
        try:
            server.render(base + "/missing", engine)
            print(f"{engine}: 404 NOT taken as a failure")
            bad += 1
        except server.Failed as e:
            print(f"{engine}: 404 failed as it should ({e})")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
