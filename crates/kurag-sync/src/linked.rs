//! Links of a web source's lists that are not pages to fetch as they are (docs/configuration.md "Web sources"):
//! with `[source.releases]`, a repository link (`github.com/<owner>/<repo>`, or a Forgejo / Gitea host of
//! `forgejo_hosts`) gives its newest releases from the release feed, one Markdown file each; with `[source.mediawiki]`,
//! a Wikipedia link gives the article as plain text through the MediaWiki API (TextExtracts), and a category link
//! (`Category:<Name>`, `#depth=N` for subcategories) every article of the category. Their files are written like the
//! pages' (the same folder, change detection and state), named by the link's name in the list.

use serde_json::Value;
use std::time::Duration;

use crate::web::{attr, tag_texts, unescape};

/// What a link of a list is.
#[derive(Debug, PartialEq)]
pub enum Kind {
    /// a repository: its release feed (Atom for GitHub, RSS for Forgejo / Gitea)
    Repo { base: String, forgejo: bool },
    /// a Wikipedia article or category (`title` with spaces, `depth` 1: the category's own articles)
    Wiki { lang: String, title: String, depth: usize },
    /// a page, fetched as it is
    Page,
}

/// The kind of `url`: repositories only with `releases`, Wikipedia only with `wiki`.
pub fn classify(url: &str, forgejo_hosts: &[String], releases: bool, wiki: bool) -> Kind {
    let Some((scheme, rest)) = url.split_once("://") else {
        return Kind::Page;
    };
    let (rest, frag) = rest.split_once('#').map_or((rest, ""), |(r, f)| (r, f));
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if releases {
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let forgejo = forgejo_hosts.iter().any(|h| h == host);
        if (host == "github.com" || forgejo) && parts.len() == 2 && !path.contains('?') {
            let repo = parts[1].trim_end_matches(".git");
            return Kind::Repo {
                base: format!("{scheme}://{host}/{}/{repo}", parts[0]),
                forgejo,
            };
        }
    }
    if wiki
        && let Some(lang) = host.strip_suffix(".wikipedia.org").map(|h| h.trim_end_matches(".m"))
        && let Some(title) = path.strip_prefix("wiki/")
        && !title.is_empty()
        && !title.contains('?')
    {
        let depth = frag
            .strip_prefix("depth=")
            .and_then(|d| d.parse().ok())
            .unwrap_or(1usize)
            .max(1);
        return Kind::Wiki {
            lang: lang.to_string(),
            title: percent_decode(title).replace('_', " "),
            depth,
        };
    }
    Kind::Page
}

pub fn percent_decode(x: &str) -> String {
    let b = x.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(h) = std::str::from_utf8(&b[i + 1..i + 3])
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The links of a Markdown list, `- [Name](URL)` (or `*`), with their names; `<!-- -->` left out.
pub fn named_links(text: &str) -> Vec<(String, String)> {
    let mut t = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<!--") {
        t.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
    }
    t.push_str(rest);
    let mut out = Vec::new();
    for line in t.lines() {
        let l = line.trim_start();
        let Some(l) = l.strip_prefix("- [").or_else(|| l.strip_prefix("* [")) else {
            continue;
        };
        let Some((name, after)) = l.split_once("](") else {
            continue;
        };
        let Some(url) = after.split([')', ' ', '\t']).next() else {
            continue;
        };
        if url.starts_with("http://") || url.starts_with("https://") {
            out.push((name.trim().to_string(), url.to_string()));
        }
    }
    out
}

/// The file `file` of the link named `name`: under its folder (`slug`), or directly in the source's folder when the
/// name has no ASCII letter or digit (a Japanese name), as the collector before #42 kept them.
pub fn under(name: &str, file: &str) -> String {
    let file = file.trim_start_matches('/');
    match slug(name) {
        s if s.is_empty() => file.to_string(),
        s => format!("{s}/{file}"),
    }
}

/// A folder name from a link's name: lower case letters and digits, `-` between.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// A file name from a release tag or an article title.
pub fn file_name(x: &str, keep: &str) -> String {
    let mut out = String::new();
    for c in x.chars() {
        if c.is_alphanumeric() || keep.contains(c) {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.chars().take(150).collect()
}

/// The default words of tags left out: pre-releases.
pub const SKIP: [&str; 6] = ["rc", "alpha", "beta", "nightly", "dev", "pre"];

/// A tag to leave out: of a sub-package (`pkg/v1.2`: the same notes again), or with one of `skip` as a word of it
/// (the tag split at what is not a letter, and between letters and digits: `v1.0.0-rc1` has `rc`).
pub fn skipped(tag: &str, skip: &[String]) -> bool {
    if tag.is_empty() || tag.contains('/') {
        return true;
    }
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut digit = false;
    for c in tag.to_lowercase().chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() && c.is_ascii_digit() != digit {
            words.push(std::mem::take(&mut cur));
        }
        digit = c.is_ascii_digit();
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words.iter().any(|w| skip.iter().any(|s| s == w))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    /// YYYY-MM-DD
    pub date: String,
    pub url: String,
    /// the notes as Markdown
    pub body: String,
}

fn tag_of(link: &str, title: &str) -> String {
    match link.rsplit_once("/tag/") {
        Some((_, t)) => percent_decode(t),
        None => title.trim().to_string(),
    }
}

/// The releases of a feed, newest first: Atom (GitHub's `releases.atom`) or RSS (Forgejo's `releases.rss`).
pub fn releases(xml: &str) -> Vec<Release> {
    let mut out = Vec::new();
    for (open, close) in [("<entry", "</entry>"), ("<item", "</item>")] {
        let mut from = 0;
        while let Some(i) = xml[from..].find(open) {
            let a = from + i;
            if !xml[a + open.len()..].starts_with(['>', ' ', '\n', '\t']) {
                from = a + open.len();
                continue;
            }
            let Some(e) = xml[a..].find(close) else { break };
            let item = &xml[a..a + e];
            from = a + e + close.len();
            let first = |t: &str| tag_texts(item, t).into_iter().next().unwrap_or_default();
            let (link, date, body) = if open == "<entry" {
                let link = item
                    .match_indices("<link")
                    .filter_map(|(j, _)| item[j..].find('>').map(|k| &item[j..j + k + 1]))
                    .find(|l| attr(l, "rel").is_none_or(|r| r == "alternate"))
                    .and_then(|l| attr(l, "href"))
                    .map(|h| unescape(&h))
                    .unwrap_or_default();
                let date: String = first("updated").chars().take(10).collect();
                (link, date, first("content"))
            } else {
                // a wrong weekday ("Tue, 02 Dec") does not lose the date: read again without it
                let when = first("pubDate");
                let when = when.trim();
                let date = chrono::DateTime::parse_from_rfc2822(when)
                    .or_else(|_| chrono::DateTime::parse_from_rfc2822(when.split_once(", ").map_or(when, |(_, r)| r)))
                    .map(|d| d.format("%Y-%m-%d").to_string())
                    .unwrap_or_default();
                let encoded = first("content:encoded");
                let body = if encoded.is_empty() {
                    first("description")
                } else {
                    encoded
                };
                (first("link"), date, body)
            };
            out.push(Release {
                tag: tag_of(&link, &first("title")),
                date,
                url: link,
                body: to_markdown(&body),
            });
        }
    }
    out
}

/// Release-note HTML as plain Markdown: headings one level below the file's `#`, lists, code blocks, paragraphs.
pub fn to_markdown(html: &str) -> String {
    let mut out = String::new();
    let (mut pre, mut skip) = (0usize, 0usize);
    let mut rest = html;
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            text_into(&mut out, rest, pre > 0, skip > 0);
            break;
        };
        text_into(&mut out, &rest[..i], pre > 0, skip > 0);
        let Some(j) = rest[i..].find('>') else {
            break;
        };
        let tag = &rest[i + 1..i + j];
        rest = &rest[i + j + 1..];
        let end = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        match (name.as_str(), end) {
            ("script" | "style", false) => skip += 1,
            ("script" | "style", true) => skip = skip.saturating_sub(1),
            ("h1" | "h2", false) => out.push_str("\n\n## "),
            ("h3" | "h4" | "h5" | "h6", false) => out.push_str("\n\n### "),
            ("li", false) => out.push_str("\n- "),
            ("p" | "div" | "br" | "tr", false) => out.push('\n'),
            ("pre", false) => {
                pre += 1;
                out.push_str("\n```\n");
            }
            ("pre", true) => {
                pre = pre.saturating_sub(1);
                out.push_str("\n```\n");
            }
            ("p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table", true) => out.push('\n'),
            _ => {}
        }
    }
    let mut t = String::new();
    for line in out.lines() {
        t.push_str(line.trim_end());
        t.push('\n');
    }
    while t.contains("\n\n\n") {
        t = t.replace("\n\n\n", "\n\n");
    }
    t.trim().to_string()
}

fn text_into(out: &mut String, text: &str, pre: bool, skip: bool) {
    if skip {
        return;
    }
    let t = unescape(text);
    if pre {
        out.push_str(&t);
    } else {
        let mut last_space = out.ends_with([' ', '\n']);
        for c in t.chars() {
            if c.is_whitespace() {
                if !last_space {
                    out.push(' ');
                }
                last_space = true;
            } else {
                out.push(c);
                last_space = false;
            }
        }
    }
}

/// Notes that are only `See <file>.md` (Forgejo projects keep them in the repository): the raw file's URL.
pub fn pointer(body: &str) -> Option<String> {
    let u = body.trim().strip_prefix("See ")?;
    if u.contains(char::is_whitespace) || !u.ends_with(".md") || !u.starts_with("http") {
        return None;
    }
    Some(if let Some(r) = u.strip_prefix("https://github.com/") {
        format!("https://raw.githubusercontent.com/{}", r.replacen("/blob/", "/", 1))
    } else {
        u.replacen("/src/branch/", "/raw/branch/", 1)
    })
}

/// The file of a release: `# <Name> <tag> (<date>)`, its source and notes (cut at `max_chars`).
pub fn note(name: &str, r: &Release, max_chars: usize) -> String {
    let mut body = if r.body.is_empty() {
        "(no release notes)".to_string()
    } else {
        r.body.clone()
    };
    if body.chars().count() > max_chars {
        body = body.chars().take(max_chars).collect::<String>()
            + &format!("\n\n(cut at {max_chars} characters; the rest: {})", r.url);
    }
    format!("# {name} {} ({})\n\nsource: {}\n\n{body}\n", r.tag, r.date, r.url)
}

/// The file of a Wikipedia article.
pub fn article(title: &str, url: &str, revision: i64, body: &str, max_chars: usize) -> String {
    let body: String = body.chars().take(max_chars).collect();
    format!("# {title}\n\nsource: {url}\nrevision: {revision}\nlicense: CC BY-SA 4.0 (Wikipedia)\n\n{body}\n")
}

/// MediaWiki API calls with the manners Wikimedia asks for: `maxlag` (a busy server says "later"), 429 waited out
/// as its Retry-After says, `interval` seconds between calls.
pub struct Wiki<'a> {
    pub http: &'a reqwest::blocking::Client,
    /// `{lang}` is filled in
    pub api: String,
    pub interval: f64,
}

impl Wiki<'_> {
    pub fn call(&self, lang: &str, q: &[(&str, &str)]) -> Result<Value, String> {
        let url = self.api.replace("{lang}", lang);
        let mut query: Vec<(&str, &str)> = vec![
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("maxlag", "5"),
        ];
        query.extend_from_slice(q);
        for attempt in 0..5u64 {
            std::thread::sleep(Duration::from_secs_f64(self.interval));
            let r = self
                .http
                .get(&url)
                .query(&query)
                .send()
                .map_err(|e| format!("{url}: {e}"))?;
            let status = r.status().as_u16();
            if status == 429 || status == 503 {
                let wait = r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(30 * (attempt + 1));
                crate::extract::log(&format!("wikipedia {lang}: HTTP {status}, waiting {wait} s"));
                std::thread::sleep(Duration::from_secs(wait));
                continue;
            }
            if !r.status().is_success() {
                return Err(format!("{url}: HTTP {status}"));
            }
            let body: Value = r.json().map_err(|e| format!("{url}: {e}"))?;
            match body["error"]["code"].as_str() {
                Some("maxlag") => {
                    std::thread::sleep(Duration::from_secs(5 * (attempt + 1)));
                    continue;
                }
                Some(_) => return Err(format!("wikipedia: {}", body["error"]["info"])),
                None => return Ok(body),
            }
        }
        Err("wikipedia: the server stayed busy (maxlag)".into())
    }

    /// The articles of a link: the article itself, or a category's articles down to `depth` levels (1: its own),
    /// at most `max` of them.
    pub fn titles(&self, lang: &str, title: &str, depth: usize, max: usize) -> Result<Vec<String>, String> {
        let lower = title.to_lowercase();
        if !(lower.starts_with("category:") || title.starts_with("カテゴリ:") || title.starts_with("Category:")) {
            return Ok(vec![title.to_string()]);
        }
        let mut seen = std::collections::HashSet::new();
        let mut pages: Vec<String> = Vec::new();
        let mut todo = std::collections::VecDeque::from([(title.to_string(), 1usize)]);
        while let Some((cat, level)) = todo.pop_front() {
            if pages.len() >= max {
                break;
            }
            if !seen.insert(cat.clone()) {
                continue;
            }
            let mut cont: Option<String> = None;
            loop {
                let mut q = vec![
                    ("list", "categorymembers"),
                    ("cmtitle", cat.as_str()),
                    ("cmtype", "page|subcat"),
                    ("cmlimit", "500"),
                ];
                if let Some(c) = &cont {
                    q.push(("cmcontinue", c.as_str()));
                }
                let body = self.call(lang, &q)?;
                for m in body["query"]["categorymembers"].as_array().into_iter().flatten() {
                    let t = m["title"].as_str().unwrap_or("").to_string();
                    match m["ns"].as_i64() {
                        Some(14) if level < depth => todo.push_back((t, level + 1)),
                        Some(0) if !pages.contains(&t) => pages.push(t),
                        _ => {}
                    }
                }
                match body["continue"]["cmcontinue"].as_str() {
                    Some(c) => cont = Some(c.to_string()),
                    None => break,
                }
            }
        }
        pages.truncate(max);
        Ok(pages)
    }

    /// The last revision of each title (50 a call): (title, revision); missing pages left out.
    pub fn revisions(&self, lang: &str, titles: &[String]) -> Result<Vec<(String, i64)>, String> {
        let mut out = Vec::new();
        for chunk in titles.chunks(50) {
            let joined = chunk.join("|");
            let body = self.call(lang, &[("prop", "info"), ("titles", joined.as_str())])?;
            for p in body["query"]["pages"].as_array().into_iter().flatten() {
                if p.get("missing").is_some() {
                    continue;
                }
                if let (Some(t), Some(r)) = (p["title"].as_str(), p["lastrevid"].as_i64()) {
                    out.push((t.to_string(), r));
                }
            }
        }
        Ok(out)
    }

    /// An article's plain text (TextExtracts gives one whole article a call).
    pub fn text(&self, lang: &str, title: &str) -> Result<String, String> {
        let body = self.call(
            lang,
            &[
                ("prop", "extracts"),
                ("explaintext", "1"),
                ("exsectionformat", "wiki"),
                ("titles", title),
            ],
        )?;
        Ok(body["query"]["pages"][0]["extract"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string())
    }
}

/// The file name of an article: its title, with what a file name cannot hold as `_`.
pub fn wiki_file(title: &str) -> String {
    let t: String = title
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(150)
        .collect();
    format!("{t}.md")
}

pub fn article_url(lang: &str, title: &str) -> String {
    format!(
        "https://{lang}.wikipedia.org/wiki/{}",
        crate::web::percent_encode(&title.replace(' ', "_"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_links() {
        let fh = vec!["codeberg.org".to_string()];
        assert_eq!(
            classify("https://github.com/o/r", &fh, true, true),
            Kind::Repo {
                base: "https://github.com/o/r".into(),
                forgejo: false
            }
        );
        assert_eq!(
            classify("https://codeberg.org/o/r.git", &fh, true, true),
            Kind::Repo {
                base: "https://codeberg.org/o/r".into(),
                forgejo: true
            }
        );
        assert_eq!(classify("https://github.com/o/r", &fh, false, true), Kind::Page);
        assert_eq!(classify("https://github.com/o/r/issues", &fh, true, true), Kind::Page);
        assert_eq!(
            classify(
                "https://ja.wikipedia.org/wiki/Category:%E6%95%B0%E5%AD%A6#depth=2",
                &fh,
                true,
                true
            ),
            Kind::Wiki {
                lang: "ja".into(),
                title: "Category:数学".into(),
                depth: 2
            }
        );
        assert_eq!(
            classify(
                "https://en.m.wikipedia.org/wiki/Rust_(programming_language)",
                &fh,
                true,
                true
            ),
            Kind::Wiki {
                lang: "en".into(),
                title: "Rust (programming language)".into(),
                depth: 1
            }
        );
        assert_eq!(
            classify("https://en.wikipedia.org/wiki/X", &fh, true, false),
            Kind::Page
        );
    }

    #[test]
    fn named_lists_slugs_and_tags() {
        let md = "- [Talos Linux](https://github.com/siderolabs/talos)\n<!-- - [Old](https://github.com/a/b) -->\n\
                  * [数学](https://ja.wikipedia.org/wiki/Category:数学#depth=2) note\ntext https://x.example/";
        assert_eq!(
            named_links(md),
            [
                (
                    "Talos Linux".to_string(),
                    "https://github.com/siderolabs/talos".to_string()
                ),
                (
                    "数学".to_string(),
                    "https://ja.wikipedia.org/wiki/Category:数学#depth=2".to_string()
                )
            ]
        );
        assert_eq!(slug("Talos Linux"), "talos-linux");
        assert_eq!(under("Talos Linux", "v1.md"), "talos-linux/v1.md");
        assert_eq!(under("数学", "群.md"), "群.md");
        let skip: Vec<String> = SKIP.iter().map(|s| s.to_string()).collect();
        for t in [
            "v1.0.0-rc1",
            "v2.0.0beta3",
            "1.2.0.dev4",
            "nightly",
            "pkg/machinery/v1.14.5",
            "v3-alpha",
        ] {
            assert!(skipped(t, &skip), "{t}");
        }
        for t in ["v1.14.5", "devtools-1.0", "v2.1.0", "release-2026.1"] {
            assert!(!skipped(t, &skip), "{t}");
        }
        assert_eq!(file_name("v1.2/x y", "._-"), "v1.2_x_y");
    }

    #[test]
    fn feeds_of_releases() {
        let atom = r#"<feed><entry><id>x</id><updated>2026-12-01T10:00:00Z</updated>
            <link rel="alternate" type="text/html" href="https://github.com/o/r/releases/tag/v1.2.0"/>
            <title>Release 1.2</title><content type="html">&lt;h2&gt;New&lt;/h2&gt;&lt;ul&gt;&lt;li&gt;a &amp;amp; b&lt;/li&gt;&lt;/ul&gt;&lt;pre&gt;x  y&lt;/pre&gt;</content></entry></feed>"#;
        let r = &releases(atom)[0];
        assert_eq!((r.tag.as_str(), r.date.as_str()), ("v1.2.0", "2026-12-01"));
        assert_eq!(r.body, "## New\n\n- a & b\n\n```\nx  y\n```");
        let rss = r#"<rss><channel><item><title>v9</title><link>https://codeberg.org/o/r/releases/tag/v9</link>
            <pubDate>Tue, 02 Dec 2026 08:00:00 +0000</pubDate><description><![CDATA[See https://codeberg.org/o/r/src/branch/main/RELEASE-NOTES.md]]></description></item></channel></rss>"#;
        let r = &releases(rss)[0];
        assert_eq!((r.tag.as_str(), r.date.as_str()), ("v9", "2026-12-02"));
        assert_eq!(
            pointer(&r.body).as_deref(),
            Some("https://codeberg.org/o/r/raw/branch/main/RELEASE-NOTES.md")
        );
        assert_eq!(
            pointer("See https://github.com/o/r/blob/main/CHANGES.md").as_deref(),
            Some("https://raw.githubusercontent.com/o/r/main/CHANGES.md")
        );
        assert_eq!(pointer("See the notes below."), None);
        assert!(
            note("R", r, 10).starts_with("# R v9 (2026-12-02)\n\nsource: https://codeberg.org/o/r/releases/tag/v9\n\n")
        );
    }
}
