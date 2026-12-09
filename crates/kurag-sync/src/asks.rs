//! Asks from the screen that need kurag-sync's reach (docs/api.md "Asks"): `work` takes them from the server every
//! few seconds, beside its runs, and answers each.
//! - `look` `{url}`: what a URL offers as a web source: its title, the feeds it names (or is), the sitemaps
//!   (robots.txt's and `/sitemap.xml`), the links to the same site, whether robots.txt allows it.
//! - `preview` `{source}`: a draft source, not saved. A web source: its first pages fetched and extracted into
//!   memory (as `fetch = "reference"`, in a folder of its own that is removed after), nothing sent. A folder source
//!   (`dir` / `shelf`): its files counted by type, and the PDFs whose text kurag-sync already read without text.
//! - `folders` `{path}`: the folders right inside one folder under a place or a root, for the screen's tree.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use toml::Table;

use crate::extract::log;
use crate::web;

/// Pages a web preview fetches
const PREVIEW_PAGES: i64 = 3;
/// Links of a page offered back (the count is of all)
const LINKS_SHOWN: usize = 200;
/// Files a folder preview counts at most
const FOLDER_MAX: usize = 50_000;

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(web::AGENT)
        .build()
        .map_err(|e| e.to_string())
}

/// The answer to one ask (`{"error"}` when it could not be answered).
pub fn answer(ask: &Value, cfg: &Table, cache: &Path) -> Value {
    let r = match ask["kind"].as_str() {
        Some("look") => match ask["url"].as_str() {
            Some(u) => look(u.trim()),
            None => Err("look needs url".into()),
        },
        Some("preview") => preview(&ask["source"], ask["id"].as_i64().unwrap_or(0), cfg, cache),
        Some("folders") => match ask["path"].as_str() {
            Some(p) => crate::roots::list(p.trim(), cfg),
            None => Err("folders needs path".into()),
        },
        other => Err(format!("unknown ask {other:?}")),
    };
    r.unwrap_or_else(|e| json!({"error": e}))
}

/// The value of an attribute in a tag's text (`<link rel="x" href='y'>`), entities as they are.
fn attr(tag: &str, name: &str) -> Option<String> {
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
fn tags<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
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

fn is_feed(kind: &str, body: &str) -> bool {
    let head: String = body.trim_start().chars().take(600).collect::<String>().to_lowercase();
    kind.contains("rss") || kind.contains("atom") || head.contains("<rss") || head.contains("<feed")
}

fn is_sitemap(body: &str) -> bool {
    let head: String = body.trim_start().chars().take(800).collect::<String>().to_lowercase();
    head.contains("<urlset") || head.contains("<sitemapindex")
}

fn sitemap_info(url: &str, body: &str) -> Value {
    let locs = web::tag_texts(body, "loc");
    let index = body.contains("<sitemapindex");
    json!({"url": url, "index": index, "entries": locs.len(), "sample": locs.iter().take(5).collect::<Vec<_>>()})
}

fn feed_info(url: &str, body: &str) -> Value {
    let items: Vec<String> = web::feed_links(body)
        .into_iter()
        .filter_map(|l| web::absolute(url, &l))
        .collect();
    let title = web::tag_texts(body, "title").into_iter().next().unwrap_or_default();
    json!({"url": url, "title": title, "items": items.len(), "sample": items.iter().take(5).collect::<Vec<_>>()})
}

/// What a URL offers as a web source.
pub fn look(url: &str) -> Result<Value, String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("not a URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("only http and https URLs".into());
    }
    let http = client()?;
    let get = |u: &str| -> Result<(u16, String, String, String), String> {
        let r = http.get(u).send().map_err(|e| format!("{u}: {e}"))?;
        let status = r.status().as_u16();
        let end = r.url().to_string();
        let kind = r
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        let body = r.text().map_err(|e| format!("{u}: {e}"))?;
        Ok((status, end, kind, body))
    };
    let origin = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""))
        + &parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    // robots.txt: may the page be fetched, and the sitemaps it names
    let robots_text = match get(&format!("{origin}/robots.txt")) {
        Ok((200, _, _, b)) => b,
        _ => String::new(),
    };
    let robots = web::Robots::parse(&robots_text);
    let path = parsed.path().to_string() + &parsed.query().map(|q| format!("?{q}")).unwrap_or_default();
    let mut sitemap_urls: Vec<String> = robots_text
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim().eq_ignore_ascii_case("sitemap")).then(|| v.trim().to_string())
        })
        .collect();
    let (status, end, kind, body) = get(url)?;
    let mut out = json!({"url": url, "final_url": end, "status": status, "content_type": kind,
        "robots_allowed": robots.allowed(&path), "crawl_delay": robots.delay,
        "title": "", "feeds": [], "sitemaps": [], "links": {"count": 0, "urls": []}});
    if !(200..300).contains(&status) {
        out["error"] = json!(format!("HTTP {status}"));
        return Ok(out);
    }
    let mut feeds = Vec::new();
    let mut sitemaps = Vec::new();
    if is_feed(&kind, &body) {
        out["is"] = json!("feed");
        feeds.push(feed_info(&end, &body));
    } else if is_sitemap(&body) {
        out["is"] = json!("sitemap");
        sitemaps.push(sitemap_info(&end, &body));
        sitemap_urls.retain(|u| u != &end);
    } else if kind.contains("pdf") || body.starts_with("%PDF") {
        out["is"] = json!("pdf");
    } else {
        out["is"] = json!("page");
        if let Some(t) = tags(&body, "title").first() {
            let low = body.to_lowercase();
            let a = low.find(&t.to_lowercase()).unwrap_or(0) + t.len();
            if let Some(b) = low[a..].find("</title>") {
                out["title"] = json!(web::unescape(body[a..a + b].trim()));
            }
        }
        // the feeds the page names
        let named: Vec<String> = tags(&body, "link")
            .into_iter()
            .filter(|t| {
                let ty = attr(t, "type").unwrap_or_default().to_lowercase();
                attr(t, "rel").is_some_and(|r| r.to_lowercase().contains("alternate"))
                    && (ty.contains("rss") || ty.contains("atom"))
            })
            .filter_map(|t| attr(t, "href").and_then(|h| web::absolute(&end, &h)))
            .collect();
        for f in named.iter().take(4) {
            match get(f) {
                Ok((200, fe, _, fb)) if is_feed("", &fb) => feeds.push(feed_info(&fe, &fb)),
                Ok((st, ..)) => feeds.push(json!({"url": f, "error": format!("HTTP {st} or not a feed")})),
                Err(e) => feeds.push(json!({"url": f, "error": e})),
            }
        }
        // links to the same site (no fragments, each once, not the page itself)
        let host = reqwest::Url::parse(&end)
            .ok()
            .and_then(|u| u.host_str().map(String::from));
        let mut links: Vec<String> = Vec::new();
        for t in tags(&body, "a") {
            let Some(h) = attr(t, "href") else { continue };
            let Some(mut u) = web::absolute(&end, &h).and_then(|u| reqwest::Url::parse(&u).ok()) else {
                continue;
            };
            u.set_fragment(None);
            if u.host_str().map(String::from) != host || !matches!(u.scheme(), "http" | "https") {
                continue;
            }
            let u = u.to_string();
            if u != end && !links.contains(&u) {
                links.push(u);
            }
        }
        out["links"] = json!({"count": links.len(), "urls": links.iter().take(LINKS_SHOWN).collect::<Vec<_>>()});
    }
    // the site's sitemap when robots.txt names none
    if sitemap_urls.is_empty() && sitemaps.is_empty() {
        sitemap_urls.push(format!("{origin}/sitemap.xml"));
    }
    for m in sitemap_urls.iter().take(4) {
        if let Ok((200, me, _, mb)) = get(m)
            && is_sitemap(&mb)
        {
            sitemaps.push(sitemap_info(&me, &mb));
        }
    }
    out["feeds"] = json!(feeds);
    out["sitemaps"] = json!(sitemaps);
    Ok(out)
}

fn to_table(v: &Value) -> Result<Table, String> {
    match toml::Value::try_from(v.clone()).map_err(|e| format!("source: {e}"))? {
        toml::Value::Table(t) => Ok(t),
        _ => Err("source must be an object".into()),
    }
}

/// A draft source, tried without saving.
fn preview(source: &Value, id: i64, cfg: &Table, cache: &Path) -> Result<Value, String> {
    let mut t = to_table(source)?;
    match t.get("type").and_then(toml::Value::as_str) {
        Some("web") => {}
        Some("dir") | Some("shelf") => return preview_folders(&t, cfg, cache),
        other => return Err(format!("no preview for type {other:?} (web, dir, shelf)")),
    }
    let name = format!("preview-{id}");
    t.insert("name".into(), toml::Value::String(name.clone()));
    t.insert("fetch".into(), toml::Value::String("reference".into()));
    t.remove("dir");
    let max = t
        .get("max_pages")
        .and_then(toml::Value::as_integer)
        .unwrap_or(PREVIEW_PAGES)
        .clamp(1, PREVIEW_PAGES);
    t.insert("max_pages".into(), toml::Value::Integer(max));
    // a folder of its own, removed after: the preview leaves nothing
    let tmp = cache.join("preview").join(&name);
    let _ = std::fs::remove_dir_all(&tmp);
    let r = web::fetch(&t, &tmp, None);
    let _ = std::fs::remove_dir_all(&tmp);
    let pages = match r? {
        web::Fetched::Mem(m) => m,
        web::Fetched::Dir(_) => BTreeMap::new(),
    };
    let list: Vec<Value> = pages
        .into_iter()
        .filter_map(|(file, text)| text.map(|x| (file, x)))
        .map(|(file, text)| {
            let (meta, body) = split_front(&text);
            let title = meta
                .lines()
                .find_map(|l| l.strip_prefix("title:").map(|v| v.trim().trim_matches('"').to_string()))
                .or_else(|| body.lines().find_map(|l| l.strip_prefix("# ").map(String::from)))
                .unwrap_or_default();
            let url = meta
                .lines()
                .find_map(|l| l.strip_prefix("url:").map(|v| v.trim().trim_matches('"').to_string()))
                .unwrap_or_default();
            json!({"file": file, "url": url, "title": title, "chars": body.chars().count(),
                "head": body.trim().chars().take(400).collect::<String>()})
        })
        .collect();
    if list.is_empty() {
        return Err("no page could be read (kurag-sync's log says why)".into());
    }
    Ok(json!({"pages": list, "tried": max}))
}

/// YAML front matter and the rest of a Markdown text.
fn split_front(text: &str) -> (&str, &str) {
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        let after = &rest[end + 4..];
        return (&rest[..end], after.strip_prefix('\n').unwrap_or(after));
    }
    ("", text)
}

/// The files of a draft folder source, counted by type; PDFs kurag-sync read before without text.
fn preview_folders(t: &Table, cfg: &Table, cache: &Path) -> Result<Value, String> {
    let strs = |v: &toml::Value| -> Vec<String> {
        match v {
            toml::Value::String(s) => vec![s.clone()],
            toml::Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            _ => vec![],
        }
    };
    let mut folders: Vec<String> = t.get("path").map(strs).unwrap_or_default();
    if let Some(toml::Value::Table(m)) = t.get("map") {
        folders.extend(m.values().flat_map(strs));
    }
    if folders.is_empty() {
        return Err("choose at least one folder".into());
    }
    let roots = crate::roots::roots(cfg);
    if let Some(f) = folders.iter().find(|f| !crate::roots::under(f, &roots)) {
        return Err(format!("{f} is not under a root of the sources file"));
    }
    let include: Vec<String> = t.get("include").map(strs).unwrap_or_else(|| vec!["**/*.md".into()]);
    let exclude: Vec<String> = t.get("exclude").map(strs).unwrap_or_default();
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    let (mut files, mut no_text, mut not_read) = (0usize, 0usize, 0usize);
    let mut sample = Vec::new();
    let mut truncated = false;
    'outer: for f in &folders {
        let root = PathBuf::from(f);
        if !root.is_dir() {
            return Err(format!("{f} is not a folder kurag-sync can read"));
        }
        for (rel, path) in crate::sync::collect(&root, &include, &exclude, None) {
            if files >= FOLDER_MAX {
                truncated = true;
                break 'outer;
            }
            files += 1;
            let ext = rel.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            *by_type.entry(ext.clone()).or_default() += 1;
            if sample.len() < 10 {
                sample.push(format!("{f}/{rel}"));
            }
            if ext == "pdf" {
                match crate::read::cached_text(&path, cache) {
                    Some(text) => {
                        let pages: Vec<&str> = text.split('\u{c}').collect();
                        let empty = pages.iter().filter(|p| crate::split::readable(p).is_none()).count();
                        if empty * 2 >= pages.len() {
                            no_text += 1;
                        }
                    }
                    None => not_read += 1,
                }
            }
        }
    }
    Ok(
        json!({"files": files, "by_type": by_type, "pdf_no_text": no_text, "pdf_not_read": not_read,
        "sample": sample, "truncated": truncated}),
    )
}

/// The loop of `work` for asks: take (the server waits a while for one) and answer. Errors are logged and the loop
/// goes on.
pub fn serve(config: PathBuf, data: PathBuf, env_file: PathBuf) {
    loop {
        if let Err(e) = once(&config, &data, &env_file) {
            log(&format!("asks: {e}"));
            std::thread::sleep(Duration::from_secs(30));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn once(config: &Path, data: &Path, env_file: &Path) -> Result<(), String> {
    let mut cfg = crate::config::load(config)?;
    let mut env = crate::config::load_env(env_file);
    env.extend(std::env::vars());
    let rag_cfg = crate::config::table(&cfg, "rag");
    let url = crate::config::string(rag_cfg, "url").ok_or("[rag] url is missing")?;
    let key_env = crate::config::string(rag_cfg, "api_key_env").unwrap_or_else(|| "RAG_API_KEY".into());
    let rag = crate::sync::Rag::new(&url, env.get(&key_env).map_or("", String::as_str));
    let fail = |e: crate::sync::Fail| match e {
        crate::sync::Fail::Http(e) | crate::sync::Fail::Net(e) => e,
    };
    let (asks, screen_roots) = rag.take_asks().map_err(fail)?;
    crate::roots::lay_screen(&mut cfg, &screen_roots);
    let cache = crate::sync::Paths::new(data).cache;
    for a in asks {
        let id = a["id"].as_i64().unwrap_or(0);
        log(&format!("asks: {} {}", a["kind"].as_str().unwrap_or("?"), id));
        let answer = answer(&a, &cfg, &cache);
        rag.answer_ask(id, &answer).map_err(fail)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_bits() {
        let t = r#"<link rel="alternate" type='application/rss+xml' href="/feed.xml?a=1&amp;b=2">"#;
        assert_eq!(attr(t, "href").as_deref(), Some("/feed.xml?a=1&b=2"));
        assert_eq!(attr(t, "type").as_deref(), Some("application/rss+xml"));
        assert_eq!(attr("<a data-href=\"x\" href=y>", "href").as_deref(), Some("y"));
        let html = "<A HREF=\"/a\">a</A><abbr>x</abbr><a\nhref='/b'>b</a>";
        assert_eq!(tags(html, "a").len(), 2);
        assert!(is_feed("", "<?xml version=\"1.0\"?><rss>") && !is_feed("text/html", "<html>"));
        assert!(is_sitemap("<?xml version=\"1.0\"?>\n<urlset xmlns=\"x\">"));
        assert_eq!(split_front("---\ntitle: T\n---\nbody"), ("title: T", "body"));
        assert_eq!(split_front("no front"), ("", "no front"));
    }
}
