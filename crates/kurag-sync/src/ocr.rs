//! OCR for scanned PDFs (`[source.ocr]`, docs/configuration.md "OCR"). A PDF whose pages mostly have no text layer
//! (fewer than `split::MIN_PAGE_CHARS` letters, at least `share` of the pages) gets those pages read by an external
//! command, one page at a time; PDFs with text keep pdftotext's text. Pages read are kept in
//! `<data>/cache/ocr/<hash>.json` (until the file's size or time or the command changes), so a book stopped by the
//! source's max_minutes goes on from the next page in the next run.

use std::path::Path;

use serde_json::{Map, Value, json};
use toml::Table;

use crate::extract::log;
use crate::read::{mtime_float, sha256_hex};
use crate::split;

/// Tesseract on one page rendered by pdftoppm (poppler). `{file}`, `{page}` (1-based) and `{lang}` are filled in.
const COMMAND: &[&str] = &[
    "sh",
    "-c",
    "pdftoppm -r 300 -gray -png -f \"$2\" -l \"$2\" \"$1\" | timeout 600 tesseract stdin stdout -l \"$3\" 2>/dev/null",
    "ocr",
    "{file}",
    "{page}",
    "{lang}",
];

pub struct Ocr {
    command: Vec<String>,
    lang: String,
    skip: Vec<String>,
    share: f64,
    deadline: Option<f64>,
    /// Part of the stamp of the files OCR applies to, so turning it on (or changing it) reads them again.
    pub hash: String,
}

/// Why a PDF's text is not complete yet.
pub enum Unfinished {
    /// The source's max_minutes came first; the pages read are kept.
    Time,
    /// The command could not run or failed (logged).
    Failed,
}

impl Ocr {
    /// From `[source.ocr]`: command (a list, default Tesseract), lang (default "jpn+eng"), skip (namespaces left
    /// out, with what is below them), share (default 0.5). None when the source has no `[source.ocr]`.
    pub fn from(src: &Table, deadline: Option<f64>) -> Result<Option<Ocr>, String> {
        let Some(t) = src.get("ocr").and_then(toml::Value::as_table) else {
            return Ok(None);
        };
        let list = |k: &str| -> Result<Option<Vec<String>>, String> {
            match t.get(k) {
                None => Ok(None),
                Some(toml::Value::Array(a)) => a
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(String::from)
                            .ok_or(format!("[source.ocr] {k}: strings only"))
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(Some),
                Some(_) => Err(format!("[source.ocr] {k} must be a list")),
            }
        };
        let command = list("command")?.unwrap_or_else(|| COMMAND.iter().map(|s| s.to_string()).collect());
        if command.is_empty() {
            return Err("[source.ocr] command is empty".into());
        }
        let lang = t
            .get("lang")
            .and_then(toml::Value::as_str)
            .unwrap_or("jpn+eng")
            .to_string();
        let share = t
            .get("share")
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .unwrap_or(0.5);
        let hash = sha256_hex(&format!("{}\0{lang}", command.join("\0")))[..16].to_string();
        Ok(Some(Ocr {
            command,
            lang,
            skip: list("skip")?.unwrap_or_default(),
            share,
            deadline,
            hash,
        }))
    }

    /// Whether OCR is for a file: a PDF whose namespace is not skipped.
    pub fn applies(&self, rel: &str, ns: &str) -> bool {
        rel.to_lowercase().ends_with(".pdf") && !self.skip.iter().any(|s| ns == s || ns.starts_with(&format!("{s}.")))
    }

    /// The text with its empty pages read by OCR, when most pages are empty; else the text as it is.
    pub fn fill(&self, path: &Path, text: String, cache_dir: &Path) -> Result<String, Unfinished> {
        let mut pages: Vec<String> = text.split('\u{c}').map(String::from).collect();
        // pdftotext ends the last page with a form feed: an empty piece after it is not a page
        if pages.len() > 1 && pages.last().is_some_and(|p| p.trim().is_empty()) {
            pages.pop();
        }
        let empty: Vec<usize> = (0..pages.len())
            .filter(|&i| split::readable(&pages[i]).is_none())
            .collect();
        if empty.is_empty() || (empty.len() as f64) < self.share * pages.len() as f64 {
            return Ok(text);
        }
        let meta = std::fs::metadata(path).map_err(|_| Unfinished::Failed)?;
        let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let file = cache_dir
            .join("ocr")
            .join(sha256_hex(&absolute.to_string_lossy())[..32].to_string() + ".json");
        let (size, mtime) = (meta.len(), mtime_float(&meta));
        let mut done: Map<String, Value> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|c| {
                c["size"].as_u64() == Some(size) && c["mtime"].as_f64() == Some(mtime) && c["ocr"] == self.hash.as_str()
            })
            .and_then(|c| c["pages"].as_object().cloned())
            .unwrap_or_default();
        let save = |done: &Map<String, Value>| {
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(
                &file,
                json!({"size": size, "mtime": mtime, "ocr": self.hash, "pages": done}).to_string(),
            );
        };
        let left = empty
            .iter()
            .filter(|i| !done.contains_key(&(*i + 1).to_string()))
            .count();
        if left > 0 {
            log(&format!("{}: OCR of {left} page(s)", path.display()));
        }
        let started = std::time::Instant::now();
        let mut read = 0usize;
        for &i in &empty {
            let key = (i + 1).to_string();
            if done.contains_key(&key) {
                continue;
            }
            if self.deadline.is_some_and(|d| crate::sync::now() > d) {
                save(&done);
                log(&format!(
                    "{}: OCR stopped by max_minutes after {read} page(s); it goes on in the next run",
                    path.display()
                ));
                return Err(Unfinished::Time);
            }
            match self.page(path, i + 1) {
                Ok(t) => {
                    done.insert(key, Value::String(t));
                    read += 1;
                    if read.is_multiple_of(10) {
                        save(&done);
                    }
                }
                Err(e) => {
                    save(&done);
                    log(&format!("{}: OCR of page {}: {e}", path.display(), i + 1));
                    return Err(Unfinished::Failed);
                }
            }
        }
        save(&done);
        if read > 0 {
            log(&format!(
                "{}: OCR done, {read} page(s), {:.1} s per page",
                path.display(),
                started.elapsed().as_secs_f64() / read as f64
            ));
        }
        for &i in &empty {
            if let Some(t) = done.get(&(i + 1).to_string()).and_then(Value::as_str) {
                pages[i] = t.to_string();
            }
        }
        Ok(pages.join("\u{c}"))
    }

    /// One page's text by the command (form feeds taken out, so pages stay apart).
    fn page(&self, path: &Path, page: usize) -> Result<String, String> {
        let fill = |a: &String| {
            a.replace("{file}", &path.to_string_lossy())
                .replace("{page}", &page.to_string())
                .replace("{lang}", &self.lang)
        };
        let out = std::process::Command::new(&self.command[0])
            .args(self.command[1..].iter().map(fill))
            .output()
            .map_err(|e| format!("{}: {e}", self.command[0]))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "{} ({})",
                out.status,
                err.trim().chars().take(200).collect::<String>()
            ));
        }
        Ok(crate::pystr::universal_newlines(String::from_utf8_lossy(&out.stdout).into_owned()).replace('\u{c}', ""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ocr(extra: &str) -> Ocr {
        let t: Table = toml::from_str(&format!("[ocr]\n{extra}")).unwrap();
        Ocr::from(&t, None).unwrap().unwrap()
    }

    #[test]
    fn where_it_applies() {
        let o = ocr("skip = [\"academic.math\"]");
        assert!(o.applies("a/b.PDF", "it.infra"));
        assert!(!o.applies("a/b.epub", "it.infra"));
        assert!(!o.applies("a/b.pdf", "academic.math.algebra"));
        assert!(o.applies("a/b.pdf", "academic.mathematics"));
        assert!(Ocr::from(&Table::new(), None).unwrap().is_none());
        assert_ne!(o.hash, ocr("lang = \"eng\"").hash);
    }

    #[test]
    fn fills_empty_pages_only_when_most_are_empty() {
        let dir = std::env::temp_dir().join(format!("kurag-ocr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = dir.join("b.pdf");
        std::fs::write(&pdf, b"x").unwrap();
        let o = ocr(
            "command = [\"sh\", \"-c\", \"printf 'page %s of the scan, long enough to count as a page of text here.\\\\f' $1\", \"x\", \"{page}\"]",
        );
        let long = "a".repeat(60);
        // one empty page of three: kept as it is
        let t = format!("{long}\u{c}{long}\u{c} \u{c}");
        assert_eq!(o.fill(&pdf, t.clone(), &dir).ok(), Some(t));
        // two of three empty: read
        let t = format!(" \u{c}{long}\u{c}\u{c}");
        let got = o.fill(&pdf, t, &dir).ok().unwrap();
        let pages: Vec<&str> = got.split('\u{c}').collect();
        assert_eq!(pages.len(), 3);
        assert!(pages[0].starts_with("page 1 of the scan") && pages[2].starts_with("page 3"));
        assert_eq!(pages[1], long);
        // kept: a failing command now changes nothing
        let mut o2 = ocr("command = [\"false\"]");
        o2.hash = o.hash.clone();
        assert!(o2.fill(&pdf, format!(" \u{c}{long}\u{c}\u{c}"), &dir).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
