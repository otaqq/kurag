//! OCR for scanned PDFs (`[source.ocr]`, docs/sources.md "OCR of scanned PDFs"). A PDF whose pages mostly have no text layer
//! (fewer than `split::MIN_PAGE_CHARS` letters, at least `share` of the pages) gets those pages read by an external
//! command, one page at a time; PDFs with text keep pdftotext's text. Pages read are kept in
//! `<data>/cache/ocr/<hash>.json` (until the file's size or time or the reader changes), so a book stopped by the
//! source's max_minutes goes on from the next page in the next run.
//!
//! The namespaces named in `[source.ocr.model]` are read by a vision model instead (formulas as LaTeX): each page is
//! rendered by pdftoppm and sent to an OpenAI-compatible server (`/chat/completions`, an image and the prompt), on
//! fixed `urls` or on machines leased from a tasukeai scheduler (`[source.ocr.model.lease]`), several pages at a
//! time. The answer is DocLang (Granite Docling v2), turned into Markdown (`doclang.rs`). When no machine is free, the
//! book keeps its old parts and is read in a later run.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use serde_json::{Map, Value, json};
use toml::Table;

use crate::extract::log;
use crate::lease::{LeaseCfg, Leases};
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
    /// Part of the stamp of the files the command reads, so turning it on (or changing it) reads them again.
    hash: String,
    model: Option<Model>,
}

/// `[source.ocr.model]`: a vision model on other machines for some namespaces.
struct Model {
    namespaces: Vec<String>,
    model: String,
    prompt: String,
    dpi: u32,
    parallel: usize,
    max_tokens: u64,
    key: String,
    urls: Vec<String>,
    lease: Option<LeaseCfg>,
    hash: String,
    http: reqwest::blocking::Client,
    /// The machines leased in this run (given back when the source's run ends, with the Ocr).
    leases: Mutex<Option<Leases>>,
    /// Asked tasukeai in this run and no machine was free: not asked again until the next run.
    none_free: Mutex<bool>,
}

/// Why a PDF's text is not complete yet.
pub enum Unfinished {
    /// The source's max_minutes came first; the pages read are kept.
    Time,
    /// The command could not run or failed (logged).
    Failed,
    /// No machine to read with (none free, or the leased ones were taken back); the pages read are kept.
    NoMachine,
}

impl Ocr {
    /// From `[source.ocr]`: command (a list, default Tesseract), lang (default "jpn+eng"), skip (namespaces left
    /// out, with what is below them), share (default 0.5), model (below). None when the source has no `[source.ocr]`.
    pub fn from(src: &Table, deadline: Option<f64>, env: &HashMap<String, String>) -> Result<Option<Ocr>, String> {
        let Some(t) = src.get("ocr").and_then(toml::Value::as_table) else {
            return Ok(None);
        };
        let command =
            list(t, "command", "[source.ocr]")?.unwrap_or_else(|| COMMAND.iter().map(|s| s.to_string()).collect());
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
        let model = match t.get("model") {
            None => None,
            Some(toml::Value::Table(m)) => Some(Model::from(m, env)?),
            Some(_) => return Err("[source.ocr] model must be a table ([source.ocr.model])".into()),
        };
        Ok(Some(Ocr {
            command,
            lang,
            skip: list(t, "skip", "[source.ocr]")?.unwrap_or_default(),
            share,
            deadline,
            hash,
            model,
        }))
    }

    /// Whether OCR is for a file: a PDF whose namespace is not skipped.
    pub fn applies(&self, rel: &str, ns: &str) -> bool {
        rel.to_lowercase().ends_with(".pdf") && !self.skip.iter().any(|s| under(ns, s))
    }

    /// The model for the namespace, when `[source.ocr.model]` names it.
    fn model_for(&self, ns: &str) -> Option<&Model> {
        self.model
            .as_ref()
            .filter(|m| m.namespaces.iter().any(|s| under(ns, s)))
    }

    /// The reader's part of a file's stamp: the command's settings, or the model's.
    pub fn stamp(&self, ns: &str) -> &str {
        self.model_for(ns).map_or(&self.hash, |m| &m.hash)
    }

    /// The text with its empty pages read by OCR, when most pages are empty; else the text as it is.
    pub fn fill(&self, path: &Path, text: String, cache_dir: &Path, ns: &str) -> Result<String, Unfinished> {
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
        let reader = self.stamp(ns).to_string();
        let meta = std::fs::metadata(path).map_err(|_| Unfinished::Failed)?;
        let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let file = cache_dir
            .join("ocr")
            .join(sha256_hex(&absolute.to_string_lossy())[..32].to_string() + ".json");
        let (size, mtime) = (meta.len(), mtime_float(&meta));
        let done: Map<String, Value> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|c| {
                c["size"].as_u64() == Some(size) && c["mtime"].as_f64() == Some(mtime) && c["ocr"] == reader.as_str()
            })
            .and_then(|c| c["pages"].as_object().cloned())
            .unwrap_or_default();
        let done = Mutex::new(done);
        let save = || {
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let pages = done.lock().unwrap().clone();
            let _ = std::fs::write(
                &file,
                json!({"size": size, "mtime": mtime, "ocr": reader, "pages": pages}).to_string(),
            );
        };
        let todo: Vec<usize> = {
            let d = done.lock().unwrap();
            empty
                .iter()
                .map(|i| i + 1)
                .filter(|p| !d.contains_key(&p.to_string()))
                .collect()
        };
        if !todo.is_empty() {
            log(&format!("{}: OCR of {} page(s)", path.display(), todo.len()));
        }
        let started = std::time::Instant::now();
        let read = match self.model_for(ns) {
            Some(m) => m.read(path, &todo, &done, &save, self.deadline)?,
            None => self.by_command(path, &todo, &done, &save)?,
        };
        save();
        if read > 0 {
            log(&format!(
                "{}: OCR done, {read} page(s), {:.1} s per page",
                path.display(),
                started.elapsed().as_secs_f64() / read as f64
            ));
        }
        let done = done.into_inner().unwrap();
        for &i in &empty {
            if let Some(t) = done.get(&(i + 1).to_string()).and_then(Value::as_str) {
                pages[i] = t.to_string();
            }
        }
        Ok(pages.join("\u{c}"))
    }

    /// The pages by the command, one at a time; the number read.
    fn by_command(
        &self,
        path: &Path,
        todo: &[usize],
        done: &Mutex<Map<String, Value>>,
        save: &dyn Fn(),
    ) -> Result<usize, Unfinished> {
        let mut read = 0usize;
        for &page in todo {
            if self.deadline.is_some_and(|d| crate::sync::now() > d) {
                save();
                log(&format!(
                    "{}: OCR stopped by max_minutes after {read} page(s); it goes on in the next run",
                    path.display()
                ));
                return Err(Unfinished::Time);
            }
            match self.page(path, page) {
                Ok(t) => {
                    done.lock().unwrap().insert(page.to_string(), Value::String(t));
                    read += 1;
                    if read.is_multiple_of(10) {
                        save();
                    }
                }
                Err(e) => {
                    save();
                    log(&format!("{}: OCR of page {page}: {e}", path.display()));
                    return Err(Unfinished::Failed);
                }
            }
        }
        Ok(read)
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

/// ns is s or below it.
fn under(ns: &str, s: &str) -> bool {
    ns == s || ns.starts_with(&format!("{s}."))
}

fn list(t: &Table, k: &str, at: &str) -> Result<Option<Vec<String>>, String> {
    match t.get(k) {
        None => Ok(None),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().map(String::from).ok_or(format!("{at} {k}: strings only")))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(format!("{at} {k} must be a list")),
    }
}

impl Model {
    /// `[source.ocr.model]`: namespaces (required), model (required), urls (OpenAI-compatible bases, e.g.
    /// "http://host:8095/v1") or `[source.ocr.model.lease]` (a tasukeai job whose endpoint is such a base; job
    /// default "ocr"), key_env (the servers' bearer key), prompt (default "<doclang>"), dpi (144), parallel (pages at
    /// a time per server, 2), max_tokens (8192).
    fn from(t: &Table, env: &HashMap<String, String>) -> Result<Model, String> {
        let at = "[source.ocr.model]";
        let namespaces = list(t, "namespaces", at)?.unwrap_or_default();
        if namespaces.is_empty() {
            return Err(format!("{at} needs namespaces (the shelves the model reads)"));
        }
        let model = t
            .get("model")
            .and_then(toml::Value::as_str)
            .ok_or(format!("{at} needs model (its name on the server)"))?
            .to_string();
        let urls: Vec<String> = list(t, "urls", at)?
            .unwrap_or_default()
            .into_iter()
            .map(|u| u.trim_end_matches('/').to_string())
            .collect();
        let lease = match t.get("lease") {
            None => None,
            Some(toml::Value::Table(l)) => {
                let mut c = LeaseCfg::from(l, env)?;
                if l.get("job").is_none() {
                    c.job = "ocr".into();
                }
                Some(c)
            }
            Some(_) => return Err(format!("{at} lease must be a table")),
        };
        if urls.is_empty() && lease.is_none() {
            return Err(format!("{at} needs urls or [source.ocr.model.lease]"));
        }
        let int = |k: &str, d: i64| t.get(k).and_then(toml::Value::as_integer).unwrap_or(d).max(1);
        let prompt = t
            .get("prompt")
            .and_then(toml::Value::as_str)
            .unwrap_or("<doclang>")
            .to_string();
        let dpi = int("dpi", 144) as u32;
        let hash = sha256_hex(&format!("model\0{model}\0{prompt}\0{dpi}"))[..16].to_string();
        Ok(Model {
            namespaces,
            model,
            prompt,
            dpi,
            parallel: int("parallel", 2) as usize,
            max_tokens: int("max_tokens", 8192) as u64,
            key: t
                .get("key_env")
                .and_then(toml::Value::as_str)
                .and_then(|k| env.get(k))
                .cloned()
                .unwrap_or_default(),
            urls,
            lease,
            hash,
            http: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(600))
                .build()
                .expect("http client"),
            leases: Mutex::new(None),
            none_free: Mutex::new(false),
        })
    }

    /// The servers to send to now: the fixed urls, or the leased machines still held (leased at the first call).
    fn servers(&self) -> Vec<String> {
        if !self.urls.is_empty() {
            return self.urls.clone();
        }
        let mut leases = self.leases.lock().unwrap();
        let mut none_free = self.none_free.lock().unwrap();
        if leases.is_none()
            && !*none_free
            && let Some(cfg) = &self.lease
        {
            match crate::lease::spread(cfg.clone()) {
                Ok(Some(l)) => *leases = Some(l),
                Ok(None) => *none_free = true,
                Err(e) => {
                    log(&format!("OCR: {e}"));
                    *none_free = true;
                }
            }
        }
        leases.as_ref().map(|l| l.endpoints()).unwrap_or_default()
    }

    /// The pages, several at a time on every server; the number read.
    fn read(
        &self,
        path: &Path,
        todo: &[usize],
        done: &Mutex<Map<String, Value>>,
        save: &(dyn Fn() + Sync),
        deadline: Option<f64>,
    ) -> Result<usize, Unfinished> {
        if todo.is_empty() {
            return Ok(0);
        }
        let servers = self.servers();
        if servers.is_empty() {
            log(&format!(
                "{}: OCR waits for a machine (none free); the book is read in a later run",
                path.display()
            ));
            return Err(Unfinished::NoMachine);
        }
        let queue: Mutex<VecDeque<usize>> = Mutex::new(todo.iter().copied().collect());
        let failed: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
        let read = Mutex::new(0usize);
        let late = || deadline.is_some_and(|d| crate::sync::now() > d);
        std::thread::scope(|s| {
            for server in &servers {
                for _ in 0..self.parallel {
                    let (queue, failed, read) = (&queue, &failed, &read);
                    s.spawn(move || {
                        loop {
                            if late() || failed.lock().unwrap().contains(server) || !self.servers().contains(server) {
                                return;
                            }
                            let Some(page) = queue.lock().unwrap().pop_front() else {
                                return;
                            };
                            match self.page(path, page, server) {
                                Ok(t) => {
                                    done.lock().unwrap().insert(page.to_string(), Value::String(t));
                                    let n = {
                                        let mut r = read.lock().unwrap();
                                        *r += 1;
                                        *r
                                    };
                                    if n.is_multiple_of(10) {
                                        save();
                                    }
                                }
                                Err(e) => {
                                    queue.lock().unwrap().push_front(page);
                                    log(&format!("{}: OCR of page {page} on {server}: {e}", path.display()));
                                    failed.lock().unwrap().insert(server.clone());
                                    return;
                                }
                            }
                        }
                    });
                }
            }
        });
        let read = read.into_inner().unwrap();
        let left = queue.into_inner().unwrap().len();
        if left == 0 {
            return Ok(read);
        }
        save();
        if late() {
            log(&format!(
                "{}: OCR stopped by max_minutes after {read} page(s); it goes on in the next run",
                path.display()
            ));
            Err(Unfinished::Time)
        } else {
            log(&format!(
                "{}: OCR read {read} page(s), {left} left: no machine to read them (taken back or failing); \
                 a later run goes on",
                path.display()
            ));
            Err(Unfinished::NoMachine)
        }
    }

    /// One page: rendered to PNG, sent with the prompt, the DocLang answer as Markdown (form feeds taken out).
    fn page(&self, path: &Path, page: usize, server: &str) -> Result<String, String> {
        let out = std::process::Command::new("pdftoppm")
            .args([
                "-r",
                &self.dpi.to_string(),
                "-png",
                "-singlefile",
                "-f",
                &page.to_string(),
            ])
            .args(["-l", &page.to_string()])
            .arg(path)
            .output()
            .map_err(|e| format!("pdftoppm: {e}"))?;
        if !out.status.success() || out.stdout.is_empty() {
            return Err(format!("pdftoppm: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let image = base64::engine::general_purpose::STANDARD.encode(&out.stdout);
        let body = json!({
            "model": self.model, "max_tokens": self.max_tokens, "temperature": 0,
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{image}")}},
                {"type": "text", "text": self.prompt}]}],
        });
        let mut req = self.http.post(format!("{server}/chat/completions")).json(&body);
        if !self.key.is_empty() {
            req = req.bearer_auth(&self.key);
        }
        let r = req.send().map_err(|e| e.to_string())?;
        let status = r.status();
        let v: Value = r.json().map_err(|e| format!("{status}: {e}"))?;
        if !status.is_success() {
            return Err(format!(
                "{status}: {}",
                v.to_string().chars().take(200).collect::<String>()
            ));
        }
        let text = v["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("no content in the answer")?;
        Ok(crate::doclang::to_markdown(text).replace('\u{c}', ""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ocr(extra: &str) -> Ocr {
        let t: Table = toml::from_str(&format!("[ocr]\n{extra}")).unwrap();
        Ocr::from(&t, None, &HashMap::new()).unwrap().unwrap()
    }

    #[test]
    fn where_it_applies() {
        let o = ocr("skip = [\"academic.math\"]");
        assert!(o.applies("a/b.PDF", "it.infra"));
        assert!(!o.applies("a/b.epub", "it.infra"));
        assert!(!o.applies("a/b.pdf", "academic.math.algebra"));
        assert!(o.applies("a/b.pdf", "academic.mathematics"));
        assert!(Ocr::from(&Table::new(), None, &HashMap::new()).unwrap().is_none());
        assert_ne!(o.hash, ocr("lang = \"eng\"").hash);
    }

    #[test]
    fn the_model_reads_its_namespaces() {
        let o = ocr("[ocr.model]\nnamespaces = [\"academic.phys\"]\nmodel = \"m\"\nurls = [\"http://h:1/v1/\"]");
        let m = o.model.as_ref().unwrap();
        assert_eq!(m.urls, vec!["http://h:1/v1".to_string()]);
        assert!(o.model_for("academic.phys.qft").is_some() && o.model_for("academic.math").is_none());
        assert_ne!(o.stamp("academic.phys"), o.stamp("it.infra"));
        let t: Table = toml::from_str("[ocr.model]\nnamespaces = [\"a\"]\nmodel = \"m\"").unwrap();
        assert!(Ocr::from(&t, None, &HashMap::new()).is_err());
        let t: Table =
            toml::from_str("[ocr.model]\nnamespaces = [\"a\"]\nmodel = \"m\"\n[ocr.model.lease]\nurl = \"http://s\"")
                .unwrap();
        let o = Ocr::from(&t, None, &HashMap::new()).unwrap().unwrap();
        assert_eq!(o.model.unwrap().lease.unwrap().job, "ocr");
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
        assert_eq!(o.fill(&pdf, t.clone(), &dir, "x").ok(), Some(t));
        // two of three empty: read
        let t = format!(" \u{c}{long}\u{c}\u{c}");
        let got = o.fill(&pdf, t, &dir, "x").ok().unwrap();
        let pages: Vec<&str> = got.split('\u{c}').collect();
        assert_eq!(pages.len(), 3);
        assert!(pages[0].starts_with("page 1 of the scan") && pages[2].starts_with("page 3"));
        assert_eq!(pages[1], long);
        // kept: a failing command now changes nothing
        let mut o2 = ocr("command = [\"false\"]");
        o2.hash = o.hash.clone();
        assert!(o2.fill(&pdf, format!(" \u{c}{long}\u{c}\u{c}"), &dir, "x").is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
