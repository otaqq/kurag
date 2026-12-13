//! Web sources (`type = "web"`, docs/configuration.md "Web sources"): the pages a source names are fetched into
//! `<data>/cache/web/<name>/pages/` (or the folder `dir`) as Markdown (and PDFs and text as they are), which run then reads like a folder: change
//! detection, namespaces, walls, chunks and deletes are those of a dir source.
//!
//! Which pages: `urls` (a list), `links` (a file of URLs, e.g. a Markdown link list; `<!-- -->` left out), `feed`
//! (RSS or Atom: the items' links; `newest` keeps each feed's first N), `sitemap` (its `<loc>`s, one level of sitemap index) and `[source.papers]`
//! (papers people picked: Hugging Face Daily Papers, by upvotes; each paper from arXiv's HTML version, else its
//! abstract page), up to `max_pages`.
//! How: robots.txt of each host is obeyed (the group of `kurag-sync`, else `*`; Disallow / Allow by the longest
//! match; Crawl-delay), requests to one host are `interval` seconds apart (default 1), a page is asked with its ETag
//! and Last-Modified so an unchanged one is not sent again (304). HTML goes through the `extract` command (stdin
//! HTML, stdout Markdown; the page's URL in `KURAG_URL`; default trafilatura's CLI); its front matter keeps the URL
//! and drops what changes on every run. Pages whose text only their scripts make go through a renderer (`render` =
//! auto: when the plain page's text is shorter than `render_min`; always: every HTML page, without a conditional
//! request): each `renderer` (a URL prefix, the page's URL appended) in turn until one gives enough text, e.g. the
//! service in backends/renderer; kurag-sync itself has no browser. A failed fetch or an empty extraction keeps the last good file. A page that
//! answers 404 / 410 three runs in a row, or that the lists no longer name, is removed with `on_gone = "delete"`,
//! kept with `on_gone = "keep"` (default). With `fetch = "reference"` nothing of the pages stays on disk: the texts go
//! from memory to the server, and only the fetch state is kept (`Fetched::Mem`).

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use toml::Table;

use crate::extract::log;
use crate::read::sha256_hex;

const DEFAULT_EXTRACT: &str = "trafilatura --output-format markdown --formatting --with-metadata --no-comments";
pub const AGENT: &str = concat!(
    "kurag-sync/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/otaqq/kurag)"
);
/// 404 / 410 this many runs in a row: gone
const GONE_AFTER: i64 = 3;

fn s<'a>(t: &'a Table, k: &str) -> Option<&'a str> {
    t.get(k).and_then(toml::Value::as_str)
}

fn strings(t: &Table, k: &str) -> Vec<String> {
    match t.get(k) {
        Some(toml::Value::String(x)) => vec![x.clone()],
        Some(toml::Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => vec![],
    }
}

/// When pages go through a renderer (a service that returns a page's HTML after its JavaScript ran; `render`,
/// `renderer`, `render_min`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RenderMode {
    Never,
    /// plain HTTP first; the renderers when its text is shorter than `min`
    Auto,
    /// the renderers for every HTML page
    Always,
}

#[derive(Debug)]
pub struct Render {
    pub mode: RenderMode,
    /// URL prefixes: the page's URL, percent-encoded, is appended. Tried in order.
    pub renderers: Vec<String>,
    /// the fewest characters of extracted text (front matter left out) that count as the page
    pub min: usize,
}

impl Render {
    pub fn of(src: &Table) -> Result<Render, String> {
        let mode = match s(src, "render").unwrap_or("never") {
            "never" => RenderMode::Never,
            "auto" => RenderMode::Auto,
            "always" => RenderMode::Always,
            other => return Err(format!("render is never, auto or always, not {other}")),
        };
        let renderers = strings(src, "renderer");
        if mode != RenderMode::Never && renderers.is_empty() {
            return Err("render needs renderer (a URL prefix, or a list of them)".into());
        }
        let min = src
            .get("render_min")
            .and_then(toml::Value::as_integer)
            .unwrap_or(200)
            .max(1) as usize;
        Ok(Render { mode, renderers, min })
    }
}

/// A web source with sources.toml's `[web]` (`renderer`, `render`, `render_min`) under its own keys; with a renderer
/// and no `render`, `render = "auto"` (it renders only pages whose plain text is too short).
pub fn with_defaults(src: &Table, cfg: &Table) -> Table {
    let mut t = src.clone();
    if let Some(w) = cfg.get("web").and_then(toml::Value::as_table) {
        for k in ["renderer", "render", "render_min"] {
            if let Some(v) = w.get(k) {
                t.entry(k).or_insert_with(|| v.clone());
            }
        }
    }
    if t.contains_key("renderer") && !t.contains_key("render") {
        t.insert("render".into(), toml::Value::String("auto".into()));
    }
    t
}

/// For the screen's "look": the characters of text of a page as fetched (`html`) and as the first renderer of
/// `[web]` that answers gives it, both through the default extract; None when `[web]` has no renderer.
/// `{"plain", "rendered", "min", "needed"}` (needed: the plain text is shorter than `min` and rendering gives more).
pub fn render_check(url: &str, html: &str, cfg: &Table) -> Option<Value> {
    let r = Render::of(&with_defaults(&Table::new(), cfg)).ok()?;
    if r.renderers.is_empty() {
        return None;
    }
    let chars = |h: &str| {
        run_extract(DEFAULT_EXTRACT, h.as_bytes(), url)
            .map(|m| text_chars(&m))
            .unwrap_or(0)
    };
    let plain = chars(html);
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .ok()?;
    for pre in &r.renderers {
        if let Ok(resp) = http.get(format!("{pre}{}", percent_encode(url))).send()
            && resp.status().is_success()
            && let Ok(h) = resp.text()
        {
            let n = chars(&h);
            return Some(json!({"plain": plain, "rendered": n, "min": r.min, "needed": plain < r.min && n > plain}));
        }
    }
    Some(json!({"plain": plain, "rendered": null, "min": r.min, "needed": false, "error": "no renderer answered"}))
}

/// The characters of an extracted text without its front matter.
pub fn text_chars(md: &str) -> usize {
    let body = md
        .strip_prefix("---\n")
        .and_then(|r| r.split_once("\n---\n"))
        .map_or(md, |(_, b)| b);
    body.trim().chars().count()
}

/// A URL as one query value (RFC 3986 unreserved characters kept).
pub fn percent_encode(x: &str) -> String {
    x.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Every http(s) URL in a text, in order, once; `<!-- -->` blocks left out.
pub fn urls_in(text: &str) -> Vec<String> {
    let mut t = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<!--") {
        t.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
    }
    t.push_str(rest);
    let mut out: Vec<String> = Vec::new();
    for start in ["https://", "http://"] {
        let mut from = 0;
        while let Some(i) = t[from..].find(start) {
            let a = from + i;
            let end = t[a..]
                .find(|c: char| c.is_whitespace() || "<>\"'`)]".contains(c))
                .map_or(t.len(), |j| a + j);
            let u = t[a..end].trim_end_matches(['.', ',', ';', ':']).to_string();
            if !out.contains(&u) {
                out.push(u);
            }
            from = end;
        }
    }
    // in the order they appear
    out.sort_by_key(|u| t.find(u.as_str()).unwrap_or(usize::MAX));
    out
}

pub fn unescape(x: &str) -> String {
    let mut out = String::with_capacity(x.len());
    let mut rest = x;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // a reference is short: look for its ';' in the first 12 bytes, cut at a character's boundary
        let mut lim = rest.len().min(12);
        while !rest.is_char_boundary(lim) {
            lim -= 1;
        }
        let end = rest[..lim].find(';');
        let ent = end.map(|e| &rest[1..e]);
        let ch = match ent {
            Some("amp") => Some('&'),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("quot") => Some('"'),
            Some("apos") => Some('\''),
            Some("nbsp") => Some(' '),
            // numeric references: &#8212; &#x2014;
            Some(n) if n.starts_with("#x") || n.starts_with("#X") => {
                u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32)
            }
            Some(n) if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of every `<tag>...</tag>` (CDATA unwrapped), in order.
pub fn tag_texts(xml: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let a = from + i;
        let after = &xml[a + open.len()..];
        // <link> and not <linkx>
        if !after.starts_with(['>', ' ', '\t', '\n', '/']) {
            from = a + open.len();
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body_start = a + open.len() + gt + 1;
        if after[..gt].ends_with('/') {
            from = body_start;
            continue;
        }
        let Some(end) = xml[body_start..].find(&close) else {
            break;
        };
        let body = xml[body_start..body_start + end].trim();
        let body = body
            .strip_prefix("<![CDATA[")
            .and_then(|b| b.strip_suffix("]]>"))
            .unwrap_or(body);
        out.push(unescape(body.trim()));
        from = body_start + end + close.len();
    }
    out
}

/// A link as an absolute URL, relative ones (`/post/`, as some Atom feeds write them) against the page they came from.
pub fn absolute(base: &str, link: &str) -> Option<String> {
    reqwest::Url::parse(base).ok()?.join(link).ok().map(String::from)
}

/// The value of an attribute in a tag's text (`<link rel="x" href='y'>`), entities as they are.
pub fn attr(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        // a whole attribute name: after a space, followed by =
        if !low[..at].ends_with([' ', '\t', '\n']) {
            continue;
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        return match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().map(|v| v.replace("&amp;", "&")),
            _ => rest.split([' ', '>', '\t', '\n']).next().map(String::from),
        };
    }
    None
}

/// The opening tags `<name ...>` of an HTML text.
pub fn tags<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    let low = html.to_lowercase();
    let open = format!("<{name}");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = low[from..].find(&open) {
        let a = from + i;
        let after = a + open.len();
        from = after;
        if !low[after..].starts_with([' ', '\t', '\n', '>']) {
            continue;
        }
        let Some(gt) = low[a..].find('>') else { break };
        out.push(&html[a..a + gt + 1]);
        from = a + gt + 1;
    }
    out
}

/// The links of an HTML page to its own host, as absolute URLs: http(s) only, without fragments, each once, not
/// the page itself.
pub fn page_links(page: &str, html: &str) -> Vec<String> {
    let host = reqwest::Url::parse(page)
        .ok()
        .and_then(|u| u.host_str().map(String::from));
    let me = reqwest::Url::parse(page).map(|mut u| {
        u.set_fragment(None);
        u.to_string()
    });
    let mut links: Vec<String> = Vec::new();
    for t in tags(html, "a") {
        let Some(h) = attr(t, "href") else { continue };
        let Some(mut u) = absolute(page, &h).and_then(|u| reqwest::Url::parse(&u).ok()) else {
            continue;
        };
        u.set_fragment(None);
        if u.host_str().map(String::from) != host || !matches!(u.scheme(), "http" | "https") {
            continue;
        }
        let u = u.to_string();
        if me.as_ref().ok() != Some(&u) && !links.contains(&u) {
            links.push(u);
        }
    }
    links
}

/// What a crawl follows (`[source.crawl]`): links of the pages reached from `start`, up to `depth` links away, on
/// the start pages' hosts, matching `include` (default: under a start page's folder) and no `exclude`.
pub struct Crawl {
    pub start: Vec<String>,
    pub depth: usize,
    include: Vec<String>,
    exclude: Vec<String>,
    hosts: Vec<String>,
}

/// Files that are not pages (pictures, archives, styles, scripts, media)
const NOT_PAGES: [&str; 22] = [
    ".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp", ".ico", ".css", ".js", ".zip", ".gz", ".tgz", ".tar", ".xz",
    ".mp3", ".mp4", ".webm", ".woff", ".woff2", ".ttf", ".exe", ".dmg",
];

impl Crawl {
    pub fn of(src: &Table) -> Result<Option<Crawl>, String> {
        let Some(t) = src.get("crawl") else { return Ok(None) };
        let t = t.as_table().ok_or("crawl is a table: start, depth, include, exclude")?;
        let start = strings(t, "start");
        if start.is_empty() {
            return Err("crawl needs start (a URL or a list)".into());
        }
        let mut hosts = Vec::new();
        let mut folders = Vec::new();
        for s in &start {
            let u = reqwest::Url::parse(s).map_err(|e| format!("crawl start {s}: {e}"))?;
            if !matches!(u.scheme(), "http" | "https") {
                return Err(format!("crawl start {s}: http or https"));
            }
            hosts.push(u.host_str().unwrap_or("").to_string());
            // the folder of the start page: https://site/docs/ stays https://site/docs/, https://site/a/b.html is https://site/a/
            folders.push(s[..s.rfind('/').map_or(s.len(), |i| i + 1)].to_string());
        }
        let depth = match t.get("depth") {
            None => 2,
            Some(v) => v.as_integer().filter(|d| *d >= 0).ok_or("crawl depth is 0 or more")? as usize,
        };
        let include = strings(t, "include");
        Ok(Some(Crawl {
            start,
            depth,
            include: if include.is_empty() { folders } else { include },
            exclude: strings(t, "exclude"),
            hosts,
        }))
    }

    /// Whether a link is followed: a start page's host, an include pattern, no exclude pattern, not a file that is
    /// not a page. A pattern is a URL prefix, or with `*` (any characters) a whole-URL pattern.
    pub fn follows(&self, url: &str) -> bool {
        let Ok(u) = reqwest::Url::parse(url) else { return false };
        let path = u.path().to_lowercase();
        self.hosts.iter().any(|h| u.host_str() == Some(h.as_str()))
            && !NOT_PAGES.iter().any(|e| path.ends_with(e))
            && self.include.iter().any(|p| matches_pattern(url, p))
            && !self.exclude.iter().any(|p| matches_pattern(url, p))
    }
}

/// A URL prefix, or with `*` a pattern of the whole URL (`*` any characters).
fn matches_pattern(url: &str, pattern: &str) -> bool {
    if !pattern.contains('*') {
        return url.starts_with(pattern);
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !url.starts_with(first) || url.len() < first.len() + last.len() || !url.ends_with(last) {
        return false;
    }
    let mut rest = &url[first.len()..url.len() - last.len()];
    for p in &parts[1..parts.len() - 1] {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    true
}

/// The pages of a feed: RSS `<item><link>`, Atom `<entry><link href>` (rel alternate or none).
pub fn feed_links(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in tag_texts(xml, "item") {
        out.extend(tag_texts(&item, "link").into_iter().filter(|l| !l.is_empty()).take(1));
    }
    for entry in tag_texts(xml, "entry") {
        let mut from = 0;
        while let Some(i) = entry[from..].find("<link") {
            let a = from + i;
            let end = entry[a..].find('>').map_or(entry.len(), |j| a + j);
            let el = &entry[a..end];
            let attr = |name: &str| {
                el.find(&format!("{name}=\"")).map(|k| {
                    let v = &el[k + name.len() + 2..];
                    unescape(&v[..v.find('"').unwrap_or(v.len())])
                })
            };
            if attr("rel").is_none_or(|r| r == "alternate")
                && let Some(h) = attr("href")
            {
                out.push(h);
                break;
            }
            from = end;
        }
    }
    out
}

/// robots.txt rules for one agent: (allow, prefix) pairs and the crawl delay.
#[derive(Default, Debug)]
pub struct Robots {
    rules: Vec<(bool, String)>,
    pub delay: Option<f64>,
}

impl Robots {
    /// The group naming `kurag-sync` if any, else `*`.
    pub fn parse(text: &str) -> Robots {
        let mut groups: Vec<(Vec<String>, Robots)> = Vec::new();
        let mut in_rules = false;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once(':') else { continue };
            let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
            match k.as_str() {
                "user-agent" => {
                    if in_rules || groups.is_empty() {
                        groups.push((Vec::new(), Robots::default()));
                    }
                    in_rules = false;
                    groups.last_mut().unwrap().0.push(v.to_lowercase());
                }
                "disallow" | "allow" if !groups.is_empty() => {
                    in_rules = true;
                    if !v.is_empty() {
                        groups.last_mut().unwrap().1.rules.push((k == "allow", v));
                    }
                }
                "crawl-delay" if !groups.is_empty() => {
                    in_rules = true;
                    groups.last_mut().unwrap().1.delay = v.parse().ok();
                }
                _ => {}
            }
        }
        let pick = |want: &dyn Fn(&str) -> bool| groups.iter().position(|(a, _)| a.iter().any(|x| want(x)));
        match pick(&|a| a.contains("kurag")).or_else(|| pick(&|a| a == "*")) {
            Some(i) => groups.swap_remove(i).1,
            None => Robots::default(),
        }
    }

    /// Whether a path (with its query) may be fetched: the longest matching rule wins, Allow on a tie.
    pub fn allowed(&self, path: &str) -> bool {
        let mut best: Option<(usize, bool)> = None;
        for (allow, prefix) in &self.rules {
            let p = prefix.trim_end_matches('$');
            let hit = if prefix.contains('*') {
                let mut at = 0;
                let mut ok = true;
                for (i, part) in p.split('*').enumerate() {
                    match path[at..].find(part) {
                        Some(j) if i > 0 || j == 0 => at += j + part.len(),
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                ok
            } else {
                path.starts_with(p)
            };
            if hit && best.is_none_or(|(l, a)| p.len() > l || (p.len() == l && *allow && !a)) {
                best = Some((p.len(), *allow));
            }
        }
        best.is_none_or(|(_, a)| a)
    }
}

/// Where a page is kept, under the source's folder: host/path, `index` for a folder, a short hash of the query,
/// the extension of what is kept (`.md` for extracted HTML).
pub fn rel_path(url: &str, ext: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split('#').next().unwrap_or(rest);
    let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
    let clean: String = path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-/%".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut p = clean.replace("/../", "/_/").replace("/./", "/");
    if p.ends_with('/') || !p.contains('/') {
        p = format!("{}/index", p.trim_end_matches('/'));
    }
    if let Some(q) = query {
        p.push_str(&format!("_q{}", &sha256_hex(q)[..10]));
    }
    // the extension of what is kept, not of the URL (page.html -> page.html.md would read oddly: drop .html)
    for e in [".html", ".htm", ".php", ".aspx", ".md", ".pdf", ".txt"] {
        if let Some(x) = p.strip_suffix(e) {
            p = x.to_string();
            break;
        }
    }
    format!("{p}{ext}")
}

/// The borderline papers the judge takes: decisions kept in `judged` (a paper is judged once), at most `max` new
/// ones per run (the rest next run); a judge that cannot answer (no machine free) stops the judging for this run.
fn judge_papers(
    judge: &dyn crate::judge::Judge,
    papers: &[Candidate],
    judged: &Path,
    take: i64,
    max: usize,
    name: &str,
) -> Vec<Page> {
    let mut kept = crate::judge::load(judged);
    let (mut out, mut asked, mut yes, mut no) = (Vec::new(), 0usize, 0usize, 0usize);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    for c in papers {
        let score = match kept.get(&c.id).and_then(|v| v["score"].as_i64()) {
            Some(s) => s,
            None => {
                if asked >= max {
                    continue;
                }
                asked += 1;
                match judge.judge(&c.title, &c.summary) {
                    Ok(v) => {
                        log(&format!(
                            "{name}: judged {} ({}): {} [{}, {}] {}",
                            c.id, c.title, v.score, v.genre, v.weight, v.reason
                        ));
                        kept.insert(c.id.clone(), crate::judge::record(&v, now));
                        v.score
                    }
                    Err(e) => {
                        log(&format!("{name}: judge: {e}; the rest waits for the next run"));
                        break;
                    }
                }
            }
        };
        if score >= take {
            yes += 1;
            let mut page = c.page.clone();
            page.meta.push(("judge_score".into(), score.to_string()));
            if let Some(g) = kept.get(&c.id).and_then(|v| v["genre"].as_str()) {
                page.meta
                    .push(("judge_genre".into(), format!("\"{}\"", g.replace('"', "'"))));
            }
            out.push(page);
        } else {
            no += 1;
        }
    }
    let waiting = papers.iter().filter(|c| !kept.contains_key(&c.id)).count();
    log(&format!(
        "{name}: judge: {yes} taken, {no} left out, {asked} asked this run, {waiting} waiting"
    ));
    if let Ok(t) = serde_json::to_string_pretty(&kept) {
        let _ = std::fs::write(judged, t);
    }
    out
}

/// A page to fetch: its URL, another to try when that one is gone (a paper's abstract page when it has no HTML
/// version), and lines for its front matter (what was known when it was picked).
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub url: String,
    pub alt: Option<String>,
    pub meta: Vec<(String, String)>,
}

impl Page {
    fn plain(url: String) -> Page {
        Page {
            url,
            alt: None,
            meta: Vec::new(),
        }
    }
}

/// A borderline paper for the judge: its page, arXiv id, title and abstract.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub page: Page,
    pub id: String,
    pub title: String,
    pub summary: String,
}

/// Papers of Hugging Face Daily Papers (`[source.papers] from = "hf-daily"`): the days from `after_days` (default 3:
/// upvotes settle) back `days` (default 7), the papers with at least `take` upvotes (default 50), and those with at
/// least `consider` (below `take`) as candidates for the judge.
pub fn hf_daily(
    get: &dyn Fn(&str) -> Result<String, String>,
    t: &Table,
    today: chrono::NaiveDate,
) -> (Vec<Page>, Vec<Candidate>) {
    let int = |k: &str, d: i64| t.get(k).and_then(toml::Value::as_integer).unwrap_or(d);
    let (after, days, take) = (int("after_days", 3), int("days", 7).max(1), int("take", 50));
    let consider = int("consider", take);
    let base = t
        .get("api")
        .and_then(toml::Value::as_str)
        .unwrap_or("https://huggingface.co/api/daily_papers");
    let (mut out, mut borderline) = (Vec::new(), Vec::new());
    for i in after..after + days {
        let day = today - chrono::Duration::days(i);
        let js: Value = match get(&format!("{base}?date={day}"))
            .and_then(|x| serde_json::from_str(&x).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => {
                log(&format!("papers: {day} not read: {e}"));
                continue;
            }
        };
        for item in js.as_array().into_iter().flatten() {
            let p = &item["paper"];
            let (Some(id), up) = (p["id"].as_str(), p["upvotes"].as_i64().unwrap_or(0)) else {
                continue;
            };
            if up < consider {
                continue;
            }
            let one = |v: &Value| v.as_str().unwrap_or("").replace('\n', " ").replace('"', "'");
            let mut meta = vec![
                ("arxiv".to_string(), id.to_string()),
                ("title".to_string(), format!("\"{}\"", one(&p["title"]))),
                ("upvotes".to_string(), up.to_string()),
                ("daily_papers".to_string(), day.to_string()),
            ];
            if let Some(o) = p["organization"]["fullname"]
                .as_str()
                .or(p["organization"]["name"].as_str())
            {
                meta.push(("organization".to_string(), format!("\"{}\"", o.replace('"', "'"))));
            }
            let page = Page {
                url: format!("https://arxiv.org/html/{id}"),
                alt: Some(format!("https://arxiv.org/abs/{id}")),
                meta,
            };
            if up < take {
                borderline.push(Candidate {
                    page,
                    id: id.to_string(),
                    title: p["title"].as_str().unwrap_or("").to_string(),
                    summary: p["summary"].as_str().unwrap_or("").to_string(),
                });
            } else {
                out.push(page);
            }
        }
    }
    (out, borderline)
}

/// The extracted Markdown with a stable front matter: the page's URL in, fields that change on every fetch
/// (`filedate`) out, and more lines (a paper's id, title, upvotes) before the extractor's own; those of the same keys
/// give way.
pub fn tidy_with(md: &str, url: &str, meta: &[(String, String)]) -> String {
    let (front, body) = match md.strip_prefix("---\n").and_then(|r| r.split_once("\n---\n")) {
        Some((f, b)) => (f.to_string(), b.to_string()),
        None => (String::new(), md.to_string()),
    };
    let mine: Vec<String> = meta.iter().map(|(k, _)| format!("{k}:")).collect();
    let mut lines: Vec<String> = front
        .lines()
        .filter(|l| {
            !l.starts_with("filedate:") && !l.starts_with("url:") && !mine.iter().any(|m| l.starts_with(m.as_str()))
        })
        .map(String::from)
        .collect();
    for (i, (k, v)) in meta.iter().enumerate() {
        lines.insert(i, format!("{k}: {v}"));
    }
    lines.insert(0, format!("url: {url}"));
    format!("---\n{}\n---\n{}\n", lines.join("\n"), body.trim_end())
}

fn run_extract(cmd: &str, html: &[u8], url: &str) -> Result<String, String> {
    let mut words = cmd.split_whitespace();
    let prog = words.next().ok_or("extract is empty")?;
    let mut child = std::process::Command::new(prog)
        .args(words)
        .env("KURAG_URL", url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("{prog}: {e}"))?;
    {
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        let html = html.to_vec();
        // written from a thread: a large page and a full stdout pipe must not wait on each other
        std::thread::spawn(move || {
            let _ = stdin.write_all(&html);
        });
    }
    let out = child.wait_with_output().map_err(|e| format!("{prog}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "{prog} exited with {}: {}",
            out.status,
            err.lines().last().unwrap_or("")
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What a fetch gives: the folder of the copies (`fetch = "download"`, default), or, for `fetch = "reference"`, each
/// page's file name with its new text, or None when it did not change (or could not be fetched, or is kept): nothing
/// of the pages is left on disk, only the fetch state (URL, ETag, Last-Modified, the text's hash).
/// A file made from a link (linked.rs): its key in the state (a URL), its file, its text, more state fields.
type Made = (String, String, String, Vec<(&'static str, Value)>);

pub enum Fetched {
    Dir(PathBuf),
    Mem(BTreeMap<String, Option<String>>),
}

/// Fetches the source's pages into `<cache>/web/<name>` (or, for reference, into memory). `judge` decides on the
/// borderline papers of `[source.papers]` (none: they are left out).
/// Adds the links a crawl follows to the pages of this run, `depth` links away, up to `max` pages in all; the ones
/// over that are counted in `left_out`.
#[allow(clippy::too_many_arguments)]
fn enqueue(
    urls: &mut Vec<Page>,
    known: &mut std::collections::HashSet<String>,
    depth_of: &mut HashMap<String, usize>,
    crawl: Option<&Crawl>,
    links: Vec<String>,
    depth: usize,
    max: usize,
    left_out: &mut usize,
) {
    let Some(c) = crawl else { return };
    for l in links {
        if known.contains(&l) || !c.follows(&l) {
            continue;
        }
        if urls.len() >= max {
            *left_out += 1;
            known.insert(l);
            continue;
        }
        known.insert(l.clone());
        depth_of.insert(l.clone(), depth);
        urls.push(Page::plain(l));
    }
}

pub fn fetch(src: &Table, cache: &Path, judge: Option<&dyn crate::judge::Judge>) -> Result<Fetched, String> {
    let name = s(src, "name").unwrap_or("web");
    let dir = cache.join("web").join(name);
    // where downloads are kept: `dir` (a folder of the person's, under a root), else the cache
    let pages = s(src, "dir").map(PathBuf::from).unwrap_or_else(|| dir.join("pages"));
    let reference = match s(src, "fetch").unwrap_or("download") {
        "download" => false,
        "reference" => true,
        other => return Err(format!("{name}: fetch is download or reference, not {other}")),
    };
    let mut mem: BTreeMap<String, Option<String>> = BTreeMap::new();
    if reference {
        // copies of an earlier download are not needed any more: their texts are in the server (a folder of the
        // person's, `dir`, is theirs: left as it is)
        if pages.exists() && src.get("dir").is_none() {
            std::fs::remove_dir_all(&pages).map_err(|e| format!("{}: {e}", pages.display()))?;
            log(&format!(
                "{name}: fetch = reference: the copies in {} removed",
                pages.display()
            ));
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    } else {
        std::fs::create_dir_all(&pages).map_err(|e| format!("{}: {e}", pages.display()))?;
        // the state stays in the cache also when the pages go to `dir`
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let state_path = dir.join("state.json");
    let mut state: Map<String, Value> = std::fs::read_to_string(&state_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let interval = src
        .get("interval")
        .and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64)))
        .unwrap_or(1.0);
    let max_pages = src
        .get("max_pages")
        .and_then(toml::Value::as_integer)
        .unwrap_or(200)
        .max(1) as usize;
    let extract = s(src, "extract").unwrap_or(DEFAULT_EXTRACT).to_string();
    let delete_gone = s(src, "on_gone") == Some("delete");
    let render = Render::of(src).map_err(|e| format!("{name}: {e}"))?;
    // a browser takes longer than a plain GET
    let render_http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    // the HTML of `u` from each renderer in turn, extracted: (Markdown, HTML, the URL it ended at) of the first with
    // at least `render.min` characters of text, else of the one with the most
    let rendered = |u: &str| -> Option<(String, String, String)> {
        let mut best: Option<(String, String, String)> = None;
        for r in &render.renderers {
            let html = match render_http.get(format!("{r}{}", percent_encode(u))).send() {
                Ok(resp) if resp.status().is_success() => {
                    let end = resp
                        .headers()
                        .get("x-render-url")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or(u)
                        .to_string();
                    match resp.text() {
                        Ok(t) => (t, end),
                        Err(e) => {
                            log(&format!("{name}: {u}: renderer {r}: {e}"));
                            continue;
                        }
                    }
                }
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    let why = resp.text().unwrap_or_default();
                    log(&format!(
                        "{name}: {u}: renderer {r}: HTTP {code} {}",
                        why.lines().next().unwrap_or("")
                    ));
                    continue;
                }
                Err(e) => {
                    log(&format!("{name}: {u}: renderer {r}: {e}"));
                    continue;
                }
            };
            let md = match run_extract(&extract, html.0.as_bytes(), u) {
                Ok(md) => md,
                Err(e) => {
                    log(&format!("{name}: {u}: renderer {r}: {e}"));
                    continue;
                }
            };
            let n = text_chars(&md);
            if n >= render.min {
                return Some((md, html.0, html.1));
            }
            log(&format!(
                "{name}: {u}: renderer {r}: {n} characters of text, fewer than render_min ({})",
                render.min
            ));
            if best.as_ref().is_none_or(|b| text_chars(&b.0) < n) {
                best = Some((md, html.0, html.1));
            }
        }
        best
    };

    // which pages
    let mut urls: Vec<Page> = strings(src, "urls").into_iter().map(Page::plain).collect();
    let crawl = Crawl::of(src).map_err(|e| format!("{name}: {e}"))?;
    if let Some(c) = &crawl {
        urls.extend(c.start.iter().cloned().map(Page::plain));
    }
    for f in strings(src, "links") {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{name}: links {f}: {e}"))?;
        urls.extend(urls_in(&text).into_iter().map(Page::plain));
    }
    let get = |u: &str| -> Result<String, String> {
        let r = http.get(u).send().map_err(|e| format!("{u}: {e}"))?;
        if !r.status().is_success() {
            return Err(format!("{u}: HTTP {}", r.status().as_u16()));
        }
        r.text().map_err(|e| format!("{u}: {e}"))
    };
    // a list that could not be read this run: what it named before is not taken as gone
    let mut partial = false;
    // a feed that lists its whole past: its newest items only (feeds list the newest first)
    let newest = src
        .get("newest")
        .and_then(toml::Value::as_integer)
        .map(|n| n.max(1) as usize);
    for f in strings(src, "feed") {
        match get(&f) {
            Ok(x) => urls.extend(
                feed_links(&x)
                    .into_iter()
                    .filter_map(|l| absolute(&f, &l))
                    .take(newest.unwrap_or(usize::MAX))
                    .map(Page::plain),
            ),
            Err(e) => {
                partial = true;
                log(&format!("{name}: feed not read: {e}"))
            }
        }
    }
    if let Some(t) = src.get("papers").and_then(toml::Value::as_table) {
        match t.get("from").and_then(toml::Value::as_str) {
            Some("hf-daily") => {
                let (papers, borderline) = hf_daily(&get, t, chrono::Local::now().date_naive());
                log(&format!(
                    "{name}: {} paper(s) at or above take, {} between consider and take",
                    papers.len(),
                    borderline.len()
                ));
                urls.extend(papers);
                let jt = t.get("judge").and_then(toml::Value::as_table);
                match (judge, jt) {
                    (Some(j), Some(jt)) if !borderline.is_empty() => {
                        let take = jt.get("take").and_then(toml::Value::as_integer).unwrap_or(7);
                        let max = jt.get("max").and_then(toml::Value::as_integer).unwrap_or(20).max(0) as usize;
                        urls.extend(judge_papers(j, &borderline, &dir.join("judged.json"), take, max, name));
                    }
                    _ if !borderline.is_empty() => log(&format!(
                        "{name}: no judge: the {} borderline paper(s) left out",
                        borderline.len()
                    )),
                    _ => {}
                }
            }
            other => log(&format!("{name}: papers from {other:?} is not known (hf-daily)")),
        }
    }
    for m in strings(src, "sitemap") {
        match get(&m) {
            Ok(x) => {
                let locs = tag_texts(&x, "loc");
                if x.contains("<sitemapindex") {
                    for sub in locs {
                        match get(&sub) {
                            Ok(y) => urls.extend(tag_texts(&y, "loc").into_iter().map(Page::plain)),
                            Err(e) => {
                                partial = true;
                                log(&format!("{name}: sitemap not read: {e}"))
                            }
                        }
                    }
                } else {
                    urls.extend(locs.into_iter().map(Page::plain));
                }
            }
            Err(e) => {
                partial = true;
                log(&format!("{name}: sitemap not read: {e}"))
            }
        }
    }
    // [source.releases] / [source.mediawiki]: repository and Wikipedia links are not pages (linked.rs)
    let rel_t = src.get("releases").and_then(toml::Value::as_table);
    let wiki_t = src.get("mediawiki").and_then(toml::Value::as_table);
    let mut repos: Vec<(String, String, bool)> = Vec::new(); // (name, base, forgejo)
    let mut wikis: Vec<(String, String, String, usize)> = Vec::new(); // (name, lang, title, depth)
    if rel_t.is_some() || wiki_t.is_some() {
        let mut names: HashMap<String, String> = HashMap::new();
        for f in strings(src, "links") {
            if let Ok(text) = std::fs::read_to_string(&f) {
                for (n, u) in crate::linked::named_links(&text) {
                    names.entry(u).or_insert(n);
                }
            }
        }
        let hosts = rel_t
            .map(|t| strings(t, "forgejo_hosts"))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| vec!["codeberg.org".to_string()]);
        let mut pages_only = Vec::new();
        for p in urls.drain(..) {
            match crate::linked::classify(&p.url, &hosts, rel_t.is_some(), wiki_t.is_some()) {
                crate::linked::Kind::Page => pages_only.push(p),
                crate::linked::Kind::Repo { base, forgejo } => {
                    let n = names
                        .get(&p.url)
                        .cloned()
                        .unwrap_or_else(|| base.rsplit('/').next().unwrap_or("repo").to_string());
                    if !repos.iter().any(|r| r.1 == base) {
                        repos.push((n, base, forgejo));
                    }
                }
                crate::linked::Kind::Wiki { lang, title, depth } => {
                    let n = names.get(&p.url).cloned().unwrap_or_else(|| title.clone());
                    wikis.push((n, lang, title, depth));
                }
            }
        }
        urls = pages_only;
    }
    let mut seen = Vec::new();
    urls.retain(|p| {
        (p.url.starts_with("http://") || p.url.starts_with("https://")) && !seen.contains(&p.url) && {
            seen.push(p.url.clone());
            true
        }
    });
    if urls.len() > max_pages {
        log(&format!(
            "{name}: {} pages named, the first {max_pages} taken (max_pages)",
            urls.len()
        ));
        urls.truncate(max_pages);
    }

    let mut robots: HashMap<String, Robots> = HashMap::new();
    let mut last_at: HashMap<String, Instant> = HashMap::new();
    let (mut fetched, mut same, mut failed) = (0usize, 0usize, 0usize);
    // a crawl: how many links away each page it reached is (the start pages 0), and links it could not take
    let mut depth_of: HashMap<String, usize> = HashMap::new();
    if let Some(c) = &crawl {
        for u in &c.start {
            depth_of.insert(u.clone(), 0);
        }
    }
    let mut known: std::collections::HashSet<String> = urls.iter().map(|p| p.url.clone()).collect();
    let mut left_out = 0usize;
    let mut next = 0;
    while next < urls.len() {
        let page = urls[next].clone();
        next += 1;
        let url = &page.url;
        // a page of the crawl: its links are followed after it (from the page, or kept from the last run)
        let follow = match (&crawl, depth_of.get(url)) {
            (Some(c), Some(d)) => *d < c.depth,
            _ => false,
        };
        let Ok(parsed) = reqwest::Url::parse(url) else {
            log(&format!("{name}: not a URL: {url}"));
            continue;
        };
        let host = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""))
            + &parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
        let rules = robots
            .entry(host.clone())
            .or_insert_with(|| match http.get(format!("{host}/robots.txt")).send() {
                Ok(r) if r.status().is_success() => Robots::parse(&r.text().unwrap_or_default()),
                _ => Robots::default(),
            });
        let path = parsed.path().to_string() + &parsed.query().map(|q| format!("?{q}")).unwrap_or_default();
        if !rules.allowed(&path) {
            log(&format!("{name}: {url}: robots.txt says no"));
            continue;
        }
        let wait = rules.delay.unwrap_or(0.0).max(interval);
        if let Some(t) = last_at.get(&host) {
            let left = wait - t.elapsed().as_secs_f64();
            if left > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(left));
            }
        }
        last_at.insert(host, Instant::now());
        let old = state.get(url).cloned().unwrap_or(json!({}));
        // a page taken from its alternative last time asks that one again
        let from = old["from"].as_str().unwrap_or(url).to_string();
        // a copy that is not there (a new `dir`, a deleted file) is fetched whole, not asked if it changed
        let have = reference || old["file"].as_str().is_some_and(|f| pages.join(f).exists());
        let ask = |u: &str, cond: bool| {
            let mut req = http.get(u);
            if cond && have {
                if let Some(e) = old["etag"].as_str() {
                    req = req.header("If-None-Match", e);
                }
                if let Some(m) = old["last_modified"].as_str() {
                    req = req.header("If-Modified-Since", m);
                }
            }
            req.send()
        };
        let mut entry = old.as_object().cloned().unwrap_or_default();
        let mut used = from.clone();
        // rendered every time: a script page's shell can stay the same while what it shows changes
        let mut sent = ask(&from, render.mode != RenderMode::Always);
        if let (Some(alt), Ok(r)) = (&page.alt, &sent)
            && (r.status().as_u16() == 404 || r.status().as_u16() == 410)
            && from != *alt
        {
            std::thread::sleep(Duration::from_secs_f64(wait));
            used = alt.clone();
            sent = ask(alt, false);
        }
        let resp = match sent {
            Ok(r) => r,
            Err(e) => {
                failed += 1;
                // a crawl's page not read: the pages under it are not taken as gone this run
                partial |= follow;
                log(&format!("{name}: {url}: {e}"));
                continue;
            }
        };
        let status = resp.status().as_u16();
        if status == 304 {
            same += 1;
            entry.insert("gone".into(), json!(0));
            if follow {
                let kept: Vec<String> = entry
                    .get("links")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let d = depth_of[url] + 1;
                enqueue(
                    &mut urls,
                    &mut known,
                    &mut depth_of,
                    crawl.as_ref(),
                    kept,
                    d,
                    max_pages,
                    &mut left_out,
                );
            }
            state.insert(url.clone(), Value::Object(entry));
            continue;
        }
        if status == 404 || status == 410 {
            partial |= follow;
            let n = entry.get("gone").and_then(Value::as_i64).unwrap_or(0) + 1;
            entry.insert("gone".into(), json!(n));
            log(&format!("{name}: {url}: HTTP {status} ({n} run(s) in a row)"));
            if delete_gone && n >= GONE_AFTER {
                if let Some(f) = entry.get("file").and_then(Value::as_str) {
                    let _ = std::fs::remove_file(pages.join(f));
                }
                state.remove(url);
            } else {
                state.insert(url.clone(), Value::Object(entry));
            }
            continue;
        }
        if !resp.status().is_success() {
            failed += 1;
            partial |= follow;
            log(&format!("{name}: {url}: HTTP {status}; the last good copy stays"));
            continue;
        }
        let final_url = resp.url().to_string();
        let header = |h: &str| resp.headers().get(h).and_then(|v| v.to_str().ok()).map(String::from);
        let (etag, modified) = (header("etag"), header("last-modified"));
        let kind = header("content-type").unwrap_or_default().to_lowercase();
        let body = match resp.bytes() {
            Ok(b) => b.to_vec(),
            Err(e) => {
                failed += 1;
                log(&format!("{name}: {url}: {e}"));
                continue;
            }
        };
        // a crawl's page: its links, kept for the runs that find it unchanged (304, no body)
        let is_html = !(kind.contains("pdf") || body.starts_with(b"%PDF") || kind.starts_with("text/plain"));
        if crawl.is_some() && depth_of.contains_key(url) {
            let links = if is_html {
                page_links(&final_url, &String::from_utf8_lossy(&body))
            } else {
                Vec::new()
            };
            if follow {
                let d = depth_of[url] + 1;
                enqueue(
                    &mut urls,
                    &mut known,
                    &mut depth_of,
                    crawl.as_ref(),
                    links.clone(),
                    d,
                    max_pages,
                    &mut left_out,
                );
            }
            entry.insert("links".into(), json!(links));
        }
        // what is kept: Markdown from HTML, a PDF or a text as they are
        let (bytes, ext) = if kind.contains("pdf") || body.starts_with(b"%PDF") {
            (body, ".pdf")
        } else if kind.starts_with("text/plain") || kind.contains("markdown") {
            (body, if kind.contains("markdown") { ".md" } else { ".txt" })
        } else {
            // the plain page's text (not asked for with render = "always"), and the renderers' when it is too short
            let plain = if render.mode == RenderMode::Always {
                None
            } else {
                match run_extract(&extract, &body, &used) {
                    Ok(md) => Some(md),
                    Err(e) => {
                        log(&format!("{name}: {url}: {e}"));
                        None
                    }
                }
            };
            let short = plain.as_ref().is_none_or(|md| text_chars(md) < render.min);
            let mut md = plain;
            if render.mode != RenderMode::Never && short {
                if let Some((r_md, r_html, r_url)) = rendered(&used) {
                    if md.as_ref().is_none_or(|p| text_chars(p) < text_chars(&r_md)) {
                        log(&format!(
                            "{name}: {url}: rendered ({} characters of text)",
                            text_chars(&r_md)
                        ));
                        // a crawl: the links the scripts made too
                        if crawl.is_some() && depth_of.contains_key(url) {
                            let more = page_links(&r_url, &r_html);
                            let mut links: Vec<String> = entry
                                .get("links")
                                .and_then(Value::as_array)
                                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                                .unwrap_or_default();
                            for l in &more {
                                if !links.contains(l) {
                                    links.push(l.clone());
                                }
                            }
                            if follow {
                                let d = depth_of[url] + 1;
                                enqueue(
                                    &mut urls,
                                    &mut known,
                                    &mut depth_of,
                                    crawl.as_ref(),
                                    more,
                                    d,
                                    max_pages,
                                    &mut left_out,
                                );
                            }
                            entry.insert("links".into(), json!(links));
                        }
                        md = Some(r_md);
                    }
                } else {
                    log(&format!("{name}: {url}: no renderer gave the page"));
                }
            }
            match md {
                Some(md) if md.trim().len() > 20 => (tidy_with(&md, &used, &page.meta).into_bytes(), ".md"),
                _ => {
                    failed += 1;
                    log(&format!("{name}: {url}: no text extracted; the last good copy stays"));
                    continue;
                }
            }
        };
        let rel = rel_path(parsed.as_str(), ext);
        let file = pages.join(&rel);
        let sha = sha256_hex(&String::from_utf8_lossy(&bytes));
        let changed = entry.get("sha").and_then(Value::as_str) != Some(sha.as_str());
        if reference {
            if changed {
                // the text in memory: a PDF only for as long as pdftotext reads it
                let text = if ext == ".pdf" {
                    let tmp = dir.join("reading.pdf");
                    std::fs::write(&tmp, &bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
                    let t = crate::read::fresh_text(&tmp);
                    let _ = std::fs::remove_file(&tmp);
                    match t {
                        Some(t) => t,
                        None => {
                            failed += 1;
                            log(&format!("{name}: {url}: the PDF gave no text"));
                            continue;
                        }
                    }
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                mem.insert(rel.clone(), Some(text));
                fetched += 1;
            } else {
                same += 1;
            }
        } else if changed || !file.exists() {
            if let Some(p) = file.parent() {
                std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            std::fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
            fetched += 1;
        } else {
            same += 1;
        }
        entry.insert("file".into(), json!(rel));
        entry.insert("from".into(), json!(used));
        entry.insert("sha".into(), json!(sha));
        entry.insert("gone".into(), json!(0));
        for (k, v) in [("etag", etag), ("last_modified", modified)] {
            match v {
                Some(v) => entry.insert(k.into(), json!(v)),
                None => entry.remove(k),
            };
        }
        state.insert(url.clone(), Value::Object(entry));
    }
    if left_out > 0 {
        // the pages the crawl did not reach are not gone
        partial = true;
        log(&format!(
            "{name}: crawl: {left_out} more link(s) found than max_pages ({max_pages}) allows; not taken this run"
        ));
    }
    // the files of releases and Wikipedia articles (linked.rs), kept by their URL in the state like pages
    let mut made_keys: Vec<String> = Vec::new();
    {
        let max_chars = |t: Option<&Table>| {
            t.and_then(|t| t.get("max_chars"))
                .and_then(toml::Value::as_integer)
                .unwrap_or(100_000)
                .max(1) as usize
        };
        // (key, file, text, more state)
        let mut made: Vec<Made> = Vec::new();
        if let Some(t) = rel_t {
            let newest = t.get("newest").and_then(toml::Value::as_integer).unwrap_or(10).max(1) as usize;
            let skip: Vec<String> = if t.contains_key("skip") {
                strings(t, "skip").iter().map(|x| x.to_lowercase()).collect()
            } else {
                crate::linked::SKIP.iter().map(|x| x.to_string()).collect()
            };
            let cut = max_chars(Some(t));
            for (n, base, forgejo) in &repos {
                std::thread::sleep(Duration::from_secs_f64(interval));
                let feed = format!("{base}/releases.{}", if *forgejo { "rss" } else { "atom" });
                let rs = match get(&feed) {
                    Ok(x) => crate::linked::releases(&x),
                    Err(e) => {
                        partial = true;
                        failed += 1;
                        log(&format!("{name}: releases of {base} not read: {e}"));
                        continue;
                    }
                };
                let rs: Vec<_> = rs
                    .into_iter()
                    .filter(|r| !crate::linked::skipped(&r.tag, &skip))
                    .take(newest)
                    .collect();
                for mut r in rs {
                    let key = if r.url.is_empty() {
                        format!("{base}/releases/tag/{}", r.tag)
                    } else {
                        r.url.clone()
                    };
                    let rel = format!(
                        "{}/{}.md",
                        crate::linked::slug(n),
                        crate::linked::file_name(&r.tag, "._-")
                    );
                    let mut more: Vec<(&str, Value)> = Vec::new();
                    if let Some(raw) = crate::linked::pointer(&r.body) {
                        // notes kept in the repository rarely change: the file is fetched once
                        let old = state.get(&key);
                        let had = old.and_then(|o| o["pointer"].as_str()) == Some(raw.as_str())
                            && (reference
                                || old
                                    .and_then(|o| o["file"].as_str())
                                    .is_some_and(|f| pages.join(f).exists()));
                        if had {
                            same += 1;
                            made_keys.push(key);
                            continue;
                        }
                        std::thread::sleep(Duration::from_secs_f64(interval));
                        match get(&raw) {
                            Ok(text) => {
                                let mut t = String::new();
                                let mut rest = text.as_str();
                                while let Some(i) = rest.find("<!--") {
                                    t.push_str(&rest[..i]);
                                    rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
                                }
                                t.push_str(rest);
                                r.body = t.trim().to_string();
                                more.push(("pointer", json!(raw)));
                            }
                            Err(e) => log(&format!("{name}: {}: the notes it points to not read: {e}", r.tag)),
                        }
                    }
                    made.push((key, rel, crate::linked::note(n, &r, cut), more));
                }
            }
        }
        if let Some(t) = wiki_t {
            let wiki = crate::linked::Wiki {
                http: &http,
                api: t
                    .get("api")
                    .and_then(toml::Value::as_str)
                    .unwrap_or("https://{lang}.wikipedia.org/w/api.php")
                    .to_string(),
                interval,
            };
            let max = t
                .get("max_pages")
                .and_then(toml::Value::as_integer)
                .unwrap_or(3000)
                .max(1) as usize;
            let cut = max_chars(Some(t));
            for (n, lang, title, depth) in &wikis {
                let got = wiki
                    .titles(lang, title, *depth, max)
                    .and_then(|ts| wiki.revisions(lang, &ts));
                let revs = match got {
                    Ok(r) => r,
                    Err(e) => {
                        partial = true;
                        failed += 1;
                        log(&format!("{name}: {title}: {e}"));
                        continue;
                    }
                };
                for (t, rev) in revs {
                    let key = crate::linked::article_url(lang, &t);
                    let old = state.get(&key);
                    if old.and_then(|o| o["revision"].as_i64()) == Some(rev)
                        && (reference
                            || old
                                .and_then(|o| o["file"].as_str())
                                .is_some_and(|f| pages.join(f).exists()))
                    {
                        same += 1;
                        made_keys.push(key);
                        continue;
                    }
                    let rel = format!("{}/{}", crate::linked::slug(n), crate::linked::wiki_file(&t));
                    // a file already there at this revision (written before the state knew it, e.g. by another
                    // tool into `dir`): taken as it is, not asked again
                    if !reference
                        && let Ok(have) = std::fs::read_to_string(pages.join(&rel))
                        && have.contains(&format!("\nrevision: {rev}\n"))
                    {
                        made.push((key, rel, have, vec![("revision", json!(rev))]));
                        continue;
                    }
                    let body = match wiki.text(lang, &t) {
                        Ok(b) if !b.is_empty() => b,
                        Ok(_) => continue,
                        Err(e) => {
                            partial = true;
                            failed += 1;
                            log(&format!("{name}: {t}: {e}"));
                            continue;
                        }
                    };
                    let text = crate::linked::article(&t, &key, rev, &body, cut);
                    made.push((key, rel, text, vec![("revision", json!(rev))]));
                }
            }
        }
        for (key, rel, text, more) in made {
            let mut entry = state.get(&key).and_then(Value::as_object).cloned().unwrap_or_default();
            let sha = sha256_hex(&text);
            let file = pages.join(&rel);
            let changed = entry.get("sha").and_then(Value::as_str) != Some(sha.as_str());
            if reference {
                if changed {
                    mem.insert(rel.clone(), Some(text));
                    fetched += 1;
                } else {
                    same += 1;
                }
            } else if changed || !file.exists() {
                if let Some(p) = file.parent() {
                    std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
                }
                std::fs::write(&file, &text).map_err(|e| format!("{}: {e}", file.display()))?;
                fetched += 1;
            } else {
                same += 1;
            }
            entry.insert("file".into(), json!(rel));
            entry.insert("sha".into(), json!(sha));
            entry.insert("gone".into(), json!(0));
            for (k, v) in more {
                entry.insert(k.into(), v);
            }
            state.insert(key.clone(), Value::Object(entry));
            made_keys.push(key);
        }
    }
    // pages the lists no longer name
    let mut named: std::collections::HashSet<&String> = urls.iter().map(|p| &p.url).collect();
    named.extend(made_keys.iter());
    let dropped: Vec<String> = state.keys().filter(|u| !named.contains(u)).cloned().collect();
    if delete_gone && !partial {
        for u in &dropped {
            if let Some(f) = state[u].get("file").and_then(Value::as_str) {
                let _ = std::fs::remove_file(pages.join(f));
            }
            state.remove(u);
        }
    }
    log(&format!(
        "{name}: {} page(s): {fetched} new or changed, {same} unchanged, {failed} failed{}",
        urls.len(),
        if dropped.is_empty() {
            String::new()
        } else {
            format!(
                ", {} no longer named ({})",
                dropped.len(),
                if delete_gone && !partial {
                    "removed"
                } else if partial {
                    "kept: a list was not read this run"
                } else {
                    "kept"
                }
            )
        }
    ));
    if reference {
        // pages not fetched anew this run (unchanged, failed, kept): their parts stay as they are
        for v in state.values() {
            if let Some(f) = v.get("file").and_then(Value::as_str) {
                mem.entry(f.to_string()).or_insert(None);
            }
        }
    }
    let sorted: BTreeMap<&String, &Value> = state.iter().collect();
    std::fs::write(&state_path, serde_json::to_string_pretty(&sorted).unwrap_or_default())
        .map_err(|e| format!("{}: {e}", state_path.display()))?;
    Ok(if reference {
        Fetched::Mem(mem)
    } else {
        Fetched::Dir(pages)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_feeds_sitemaps() {
        let md = "- [A](https://a.example/x) and https://b.example/y.\n<!-- - [C](https://c.example/) -->\n\
                  - [A again](https://a.example/x)";
        assert_eq!(urls_in(md), ["https://a.example/x", "https://b.example/y"]);
        let rss = "<rss><channel><link>https://site/</link><item><title>t</title><link>https://site/p1</link></item>\
                   <item><link><![CDATA[https://site/p2?a=1&amp;b=2]]></link></item></channel></rss>";
        assert_eq!(feed_links(rss), ["https://site/p1", "https://site/p2?a=1&b=2"]);
        let atom = r#"<feed><link href="https://site/"/><entry><link rel="replies" href="x"/><link href="https://site/e1"/></entry></feed>"#;
        assert_eq!(feed_links(atom), ["https://site/e1"]);
        let rel = r#"<feed><entry><link href="/startup-program/" rel="alternate"/></entry></feed>"#;
        let l = feed_links(rel);
        assert_eq!(
            absolute("https://sakana.example/feed.xml", &l[0]).as_deref(),
            Some("https://sakana.example/startup-program/")
        );
        assert_eq!(
            absolute("https://a.example/f.xml", "https://b.example/x").as_deref(),
            Some("https://b.example/x")
        );
        let map = "<urlset><url><loc> https://s/a </loc></url><url><loc>https://s/b</loc></url></urlset>";
        assert_eq!(tag_texts(map, "loc"), ["https://s/a", "https://s/b"]);
    }

    /// A small site on 127.0.0.1: every page has an ETag, a request that sends it back gets 304. The paths asked
    /// are recorded. A path ending in `*` answers every path it begins.
    fn site(pages: &'static [(&'static str, &'static str)]) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut first = String::new();
                let _ = r.read_line(&mut first);
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut cond = false;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    cond |= h.to_lowercase().starts_with("if-none-match");
                }
                log.lock().unwrap().push(path.clone());
                let mut c = c;
                let reply = match pages
                    .iter()
                    .find(|(p, _)| *p == path || p.strip_suffix('*').is_some_and(|pre| path.starts_with(pre)))
                {
                    Some(_) if cond => {
                        "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n".to_string()
                    }
                    Some((_, body)) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    ),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                };
                let _ = c.write_all(reply.as_bytes());
            }
        });
        (base, asked)
    }

    #[test]
    fn entities() {
        assert_eq!(
            unescape("A &#8212; B &#x2014; &amp;lt; &#39;x&#x27; &nbsp;&bogus; & done"),
            "A — B — &lt; 'x'  &bogus; & done"
        );
        // an & before multi-byte characters is not a reference, and is not cut inside one
        assert_eq!(unescape("a & b–c–d"), "a & b–c–d");
    }

    #[test]
    fn crawl_patterns_and_links() {
        assert!(matches_pattern("https://s/docs/a", "https://s/docs/"));
        assert!(matches_pattern("https://s/docs/v1/api/x", "https://s/docs/*/api/*"));
        assert!(!matches_pattern("https://s/blog/x", "https://s/docs/*"));
        let t: Table = "[crawl]\nstart = \"https://s.example/docs/intro.html\"\nexclude = [\"*/old/*\"]"
            .parse()
            .unwrap();
        let c = Crawl::of(&t).unwrap().unwrap();
        assert_eq!(c.depth, 2);
        assert!(c.follows("https://s.example/docs/b.html"));
        assert!(!c.follows("https://s.example/blog/b.html")); // outside the start's folder
        assert!(!c.follows("https://other.example/docs/b.html"));
        assert!(!c.follows("https://s.example/docs/old/b.html"));
        assert!(!c.follows("https://s.example/docs/pic.PNG"));
        assert!(Crawl::of(&"[crawl]\ndepth = 1".parse().unwrap()).is_err());
        let html = r#"<a href="b.html#top">b</a><a href="/docs/intro.html">me</a><a href="https://x.example/">x</a><a href="b.html">again</a>"#;
        assert_eq!(
            page_links("https://s.example/docs/intro.html", html),
            ["https://s.example/docs/b.html"]
        );
    }

    #[test]
    fn crawl_a_site() {
        static PAGES: [(&str, &str); 6] = [
            (
                "/docs/",
                r#"<a href="a.html">a</a> <a href="b.html">b</a> <a href="/blog/x">out</a> <a href="pic.png">p</a>"#,
            ),
            ("/docs/a.html", r#"<p>page a, long enough</p><a href="c.html">c</a>"#),
            ("/docs/b.html", "<p>page b, long enough to keep</p>"),
            ("/docs/c.html", r#"<p>page c, long enough</p><a href="d.html">d</a>"#),
            ("/docs/d.html", "<p>page d, three links away</p>"),
            ("/blog/x", "<p>not under docs</p>"),
        ];
        let (base, asked) = site(&PAGES);
        let cache = std::env::temp_dir().join(format!("kurag-crawl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let cfg = |max: usize| -> Table {
            format!(
                "name = \"c\"\nfetch = \"reference\"\nextract = \"cat\"\ninterval = 0.0\nmax_pages = {max}\n\
                 on_gone = \"delete\"\n[crawl]\nstart = \"{base}/docs/\"\ndepth = 2\n"
            )
            .parse()
            .unwrap()
        };
        let keys = |f: Fetched| match f {
            Fetched::Mem(m) => m.into_iter().map(|(k, v)| (k, v.is_some())).collect::<Vec<_>>(),
            Fetched::Dir(_) => panic!("reference"),
        };
        // depth 2: the start, a and b, then c; not d (three away), not the blog, not the picture
        let got = keys(fetch(&cfg(10), &cache, None).unwrap());
        assert_eq!(got.len(), 4, "{got:?}");
        assert!(got.iter().all(|(_, new)| *new));
        let asked_paths = |a: &std::sync::Mutex<Vec<String>>| a.lock().unwrap().clone();
        let first = asked_paths(&asked);
        assert!(
            !first
                .iter()
                .any(|p| p == "/docs/d.html" || p == "/blog/x" || p.ends_with(".png")),
            "{first:?}"
        );
        // again: every page answers 304, and the crawl goes on through the links kept from the last run
        asked.lock().unwrap().clear();
        let got = keys(fetch(&cfg(10), &cache, None).unwrap());
        assert_eq!(got.len(), 4);
        assert!(got.iter().all(|(_, new)| !*new));
        assert!(asked_paths(&asked).iter().any(|p| p == "/docs/c.html"));
        // max_pages 2: the crawl is cut, and the pages it did not reach are not deleted though on_gone = delete
        let got = keys(fetch(&cfg(2), &cache, None).unwrap());
        assert_eq!(got.len(), 4, "{got:?}");
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn releases_and_wikipedia_from_a_link_list() {
        // a Forgejo host (the test site) with a release feed, a release whose notes point to a file, a pre-release;
        // a MediaWiki API whose one answer serves the category, revision and text queries
        static PAGES: [(&str, &str); 5] = [
            (
                "/o/r/releases.rss",
                "<rss><channel>\
                 <item><title>v3-rc1</title><link>http://h/o/r/releases/tag/v3-rc1</link><description>rc</description></item>\
                 <item><title>v2</title><link>http://h/o/r/releases/tag/v2</link><pubDate>Wed, 02 Dec 2026 08:00:00 +0000</pubDate>\
                 <description>&lt;p&gt;Fixed &lt;b&gt;x&lt;/b&gt;&lt;/p&gt;</description></item>\
                 <item><title>v1</title><link>http://h/o/r/releases/tag/v1</link><description>v1 notes</description></item>\
                 </channel></rss>",
            ),
            ("/unused", ""),
            (
                "/w/api.php*",
                r#"{"query":{"categorymembers":[{"ns":0,"title":"Alpha"},{"ns":14,"title":"Category:Sub"}],"pages":[{"title":"Alpha","lastrevid":7,"extract":"Alpha is a letter."}]}}"#,
            ),
            ("/p.html", "<p>a page with enough words to be kept as one</p>"),
            ("/robots.txt", ""),
        ];
        let (base, asked) = site(&PAGES);
        let dir = std::env::temp_dir().join(format!("kurag-linked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let links = dir.join("links.md");
        std::fs::write(
            &links,
            format!(
                "- [My Tool]({base}/o/r)\n- [Letters](https://en.wikipedia.org/wiki/Category:Letters)\n- [Page]({base}/p.html)\n"
            ),
        )
        .unwrap();
        let host = base.trim_start_matches("http://").to_string();
        let cfg: Table = format!(
            "name = \"l\"\nextract = \"cat\"\ninterval = 0.0\nlinks = \"{}\"\ndir = \"{}\"\n\
             [releases]\nforgejo_hosts = [\"{host}\"]\n[mediawiki]\napi = \"{base}/w/api.php\"\n",
            links.display(),
            dir.join("pages").display()
        )
        .parse()
        .unwrap();
        let fetched = |c: &Table| match fetch(c, &dir.join("cache"), None).unwrap() {
            Fetched::Dir(d) => d,
            Fetched::Mem(_) => panic!("download"),
        };
        let pages = fetched(&cfg);
        let read = |r: &str| std::fs::read_to_string(pages.join(r)).unwrap_or_default();
        let v2 = read("my-tool/v2.md");
        assert!(
            v2.starts_with("# My Tool v2 (2026-12-02)\n\nsource: http://h/o/r/releases/tag/v2\n\nFixed x"),
            "{v2}"
        );
        assert!(!pages.join("my-tool/v3-rc1.md").exists(), "a pre-release is left out");
        let alpha = read("letters/Alpha.md");
        assert!(
            alpha.contains("revision: 7\nlicense: CC BY-SA 4.0 (Wikipedia)\n\nAlpha is a letter."),
            "{alpha}"
        );
        assert!(
            pages.join(rel_path(&format!("{base}/p.html"), ".md")).exists(),
            "other links stay pages"
        );
        // again: the article's revision is the same, so its text is not asked for
        let api_calls = |a: &std::sync::Mutex<Vec<String>>| {
            a.lock().unwrap().iter().filter(|p| p.starts_with("/w/api.php")).count()
        };
        let first = api_calls(&asked);
        assert_eq!(first, 3, "category, revisions, text");
        asked.lock().unwrap().clear();
        fetched(&cfg);
        assert_eq!(api_calls(&asked), 2, "category and revisions only");
        assert_eq!(read("letters/Alpha.md"), alpha);
        // a new state (another source, the same folder): the file at the same revision is not asked for again
        std::fs::remove_dir_all(dir.join("cache")).unwrap();
        asked.lock().unwrap().clear();
        fetched(&cfg);
        assert_eq!(api_calls(&asked), 2, "the file there is at revision 7");
        assert_eq!(read("letters/Alpha.md"), alpha);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn render_settings() {
        assert_eq!(text_chars("---\nurl: x\n---\n  abc \n"), 3);
        assert_eq!(text_chars("no front matter"), 15);
        assert_eq!(
            percent_encode("https://a.example/p?q=1&r=ü"),
            "https%3A%2F%2Fa.example%2Fp%3Fq%3D1%26r%3D%C3%BC"
        );
        let r = Render::of(&"".parse().unwrap()).unwrap();
        assert_eq!((r.mode, r.min), (RenderMode::Never, 200));
        // [web] under the source's own keys; a renderer and no render: auto
        let cfg: Table = "[web]\nrenderer = [\"http://r/a?u=\", \"http://r/b?u=\"]\nrender_min = 120"
            .parse()
            .unwrap();
        let r = Render::of(&with_defaults(&"name = \"s\"".parse().unwrap(), &cfg)).unwrap();
        assert_eq!((r.mode, r.renderers.len(), r.min), (RenderMode::Auto, 2, 120));
        let r = Render::of(&with_defaults(
            &"render = \"never\"\nrender_min = 50".parse().unwrap(),
            &cfg,
        ))
        .unwrap();
        assert_eq!((r.mode, r.min), (RenderMode::Never, 50));
        assert_eq!(
            Render::of(&with_defaults(
                &"renderer = \"http://own?u=\"".parse().unwrap(),
                &Table::new()
            ))
            .unwrap()
            .mode,
            RenderMode::Auto
        );
        assert_eq!(
            Render::of(&with_defaults(&Table::new(), &Table::new())).unwrap().mode,
            RenderMode::Never
        );
        assert!(Render::of(&"render = \"auto\"".parse().unwrap()).is_err()); // no renderer
        assert!(Render::of(&"render = \"sometimes\"\nrenderer = \"x\"".parse().unwrap()).is_err());
        let r = Render::of(
            &"render = \"always\"\nrenderer = [\"a\", \"b\"]\nrender_min = 50"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!((r.mode, r.renderers.len(), r.min), (RenderMode::Always, 2, 50));
    }

    #[test]
    fn render_pages() {
        // /app is a script page (its plain HTML has little text); /r1 is a renderer that fails (404), /r2 one that
        // renders. extract = cat: the HTML is the "text", so its length decides.
        static PAGES: [(&str, &str); 3] = [
            ("/app", r#"<div id="root"></div><script src="app.js"></script>"#),
            (
                "/plain",
                "<p>a plain page whose own HTML already has enough text to be kept as it is, no renderer needed</p>",
            ),
            (
                "/r2*",
                "<h1>Rendered</h1><p>the text the page's scripts made, long enough to count as the page itself</p>",
            ),
        ];
        let (base, asked) = site(&PAGES);
        let cache = std::env::temp_dir().join(format!("kurag-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let cfg = |mode: &str| -> Table {
            format!(
                "name = \"r\"\nfetch = \"reference\"\nextract = \"cat\"\ninterval = 0.0\n\
                 urls = [\"{base}/app\", \"{base}/plain\"]\nrender = \"{mode}\"\nrender_min = 80\n\
                 renderer = [\"{base}/r1?u=\", \"{base}/r2?u=\"]\n"
            )
            .parse()
            .unwrap()
        };
        let texts = |f: Fetched| match f {
            Fetched::Mem(m) => m,
            Fetched::Dir(_) => panic!("reference"),
        };
        let renders = |a: &std::sync::Mutex<Vec<String>>, page: &str| {
            let enc = percent_encode(&format!("{base}{page}"));
            a.lock().unwrap().iter().filter(|p| p.ends_with(&enc)).count()
        };
        // auto: /app is rendered (r1 failed, r2 gave it), /plain is kept as it is
        let got = texts(fetch(&cfg("auto"), &cache, None).unwrap());
        let app = got.iter().find(|(k, _)| k.contains("app")).unwrap().1.clone().unwrap();
        assert!(app.contains("Rendered"), "{app}");
        let plain = got
            .iter()
            .find(|(k, _)| k.contains("plain"))
            .unwrap()
            .1
            .clone()
            .unwrap();
        assert!(plain.contains("a plain page"));
        assert_eq!(renders(&asked, "/app"), 2); // r1, then r2
        assert_eq!(renders(&asked, "/plain"), 0);
        // always: both pages go to the renderers, without a conditional request (no 304 for the shell)
        asked.lock().unwrap().clear();
        let got = texts(fetch(&cfg("always"), &cache, None).unwrap());
        assert!(renders(&asked, "/plain") >= 1);
        // /plain's text is now the rendered one: changed
        let plain = got
            .iter()
            .find(|(k, _)| k.contains("plain"))
            .unwrap()
            .1
            .clone()
            .unwrap();
        assert!(plain.contains("Rendered"));
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn robots_rules() {
        let r = Robots::parse(
            "User-agent: other\nDisallow: /\n\nUser-agent: *\nDisallow: /private\nAllow: /private/ok\n\
             Disallow: /*.pdf$\nCrawl-delay: 2\n",
        );
        assert!(r.allowed("/docs/a") && r.allowed("/private/ok/x"));
        assert!(!r.allowed("/private/x") && !r.allowed("/files/a.pdf"));
        assert_eq!(r.delay, Some(2.0));
        let mine = Robots::parse("User-agent: *\nDisallow: /\nUser-agent: kurag-sync\nDisallow: /tmp\n");
        assert!(mine.allowed("/docs") && !mine.allowed("/tmp/a"));
        assert!(Robots::parse("").allowed("/anything"));
    }

    #[test]
    fn daily_papers() {
        let day = |d: &str| {
            let up = if d.ends_with("06") { [60, 25, 5] } else { [80, 10, 50] };
            format!(
                r#"[{{"paper": {{"id": "2612.0{d}1", "title": "A \"quoted\" title", "upvotes": {}, "organization": {{"fullname": "Lab"}}}}}},
                {{"paper": {{"id": "2612.0{d}2", "title": "B", "upvotes": {}}}}}, {{"paper": {{"id": "2612.0{d}3", "title": "C", "upvotes": {}}}}}]"#,
                up[0], up[1], up[2]
            )
        };
        let get = |u: &str| -> Result<String, String> { Ok(day(&u[u.len() - 2..])) };
        let t: Table = "from = \"hf-daily\"\nafter_days = 3\ndays = 2\ntake = 50\nconsider = 20\n"
            .parse()
            .unwrap();
        let (pages, borderline) = hf_daily(&get, &t, chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap());
        // 12-06: 60 taken, 25 borderline; 12-05: 80 and 50 taken
        assert_eq!(pages.len(), 3);
        assert_eq!(borderline.len(), 1);
        assert_eq!(borderline[0].id, "2612.0062");
        // the judge: judged once, kept; at most max per run
        struct Fixed(std::cell::Cell<usize>);
        impl crate::judge::Judge for Fixed {
            fn judge(&self, title: &str, _: &str) -> Result<crate::judge::Verdict, String> {
                self.0.set(self.0.get() + 1);
                let score = if title == "B" { 8 } else { 3 };
                Ok(crate::judge::Verdict {
                    score,
                    genre: "g".into(),
                    weight: "high".into(),
                    reason: "r".into(),
                })
            }
        }
        let d = std::env::temp_dir().join(format!("kurag-judge-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = Fixed(std::cell::Cell::new(0));
        let taken = judge_papers(&f, &borderline, &d.join("judged.json"), 7, 20, "t");
        assert_eq!(taken.len(), 1);
        assert!(taken[0].meta.contains(&("judge_score".into(), "8".into())));
        judge_papers(&f, &borderline, &d.join("judged.json"), 7, 20, "t");
        assert_eq!(f.0.get(), 1); // kept, not asked again
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(pages[0].url, "https://arxiv.org/html/2612.0061");
        assert_eq!(pages[0].alt.as_deref(), Some("https://arxiv.org/abs/2612.0061"));
        assert!(pages[0].meta.contains(&("title".into(), "\"A 'quoted' title\"".into())));
        assert!(pages[0].meta.contains(&("organization".into(), "\"Lab\"".into())));
        let md = tidy_with("---\ntitle: x\n---\n## H\n", "https://arxiv.org/html/1", &pages[0].meta);
        assert!(md.starts_with("---\nurl: https://arxiv.org/html/1\narxiv: 2612.0061\ntitle: \"A 'quoted' title\"\n"));
        assert_eq!(md.matches("title:").count(), 1);
    }

    #[test]
    fn paths_and_front_matter() {
        assert_eq!(
            rel_path("https://a.example/docs/intro.html", ".md"),
            "a.example/docs/intro.md"
        );
        assert_eq!(rel_path("https://a.example/docs/", ".md"), "a.example/docs/index.md");
        assert_eq!(rel_path("https://a.example", ".md"), "a.example/index.md");
        assert!(rel_path("https://a.example/p?id=3", ".md").starts_with("a.example/p_q"));
        assert_eq!(rel_path("https://a.example/f.pdf", ".pdf"), "a.example/f.pdf");
        let md = "---\ntitle: T\nfiledate: \"2026-12-09\"\nurl: x\n---\n## Head\n\ntext\n";
        assert_eq!(
            tidy_with(md, "https://u/", &[]),
            "---\nurl: https://u/\ntitle: T\n---\n## Head\n\ntext\n"
        );
        assert_eq!(
            tidy_with("## H\n", "https://u/", &[]),
            "---\nurl: https://u/\n---\n## H\n"
        );
    }
}
