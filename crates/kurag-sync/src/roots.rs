//! Allowed roots: the folders under which the screen may point a source. They come from `roots` at the top of the
//! sources file and from the screen (kept by the server). A root is a path, or a table `{path = "...", wall = "..."}`
//! whose folders are shown only under that wall's scope.
//!
//! Places: what kurag-sync can see, under which the screen may add roots: `places` in the sources file, or else the
//! mount points of this machine or container (`/proc/self/mountinfo`), without the system's own and the one it works
//! in (its settings and `.env`). kurag-sync sends
//! them with the sources, takes a screen root only under a place, and refuses a path the screen set outside every
//! root. The screen opens folders one level at a time (the `folders` ask, [`list`]).

use std::path::{Component, Path};

use serde_json::{Value, json};
use toml::{Table, Value as Toml};

/// Folders listed at most in one folder (the count is of all)
const MAX_LISTED: usize = 2_000;
/// Mount points that are the system's, not data (and everything under them)
const SYSTEM: [&str; 9] = ["/proc", "/sys", "/dev", "/run", "/etc", "/boot", "/tmp", "/var", "/usr"];

pub struct Root {
    pub path: String,
    pub wall: Option<String>,
}

pub fn roots(cfg: &Table) -> Vec<Root> {
    cfg.get("roots")
        .and_then(Toml::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| match r {
                    Toml::String(p) => Some(Root {
                        path: p.clone(),
                        wall: None,
                    }),
                    Toml::Table(t) => t.get("path").and_then(Toml::as_str).map(|p| Root {
                        path: p.to_string(),
                        wall: t.get("wall").and_then(Toml::as_str).map(String::from),
                    }),
                    _ => None,
                })
                .map(|r| Root {
                    path: r.path.trim_end_matches('/').to_string(),
                    ..r
                })
                .filter(|r| !r.path.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// True when path is absolute, plain (no `.` or `..`) and is a root or lies under one.
pub fn under(path: &str, roots: &[Root]) -> bool {
    let p = Path::new(path);
    if !p.is_absolute()
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    let p = path.trim_end_matches('/');
    roots
        .iter()
        .any(|r| p == r.path || p.starts_with(&format!("{}/", r.path)))
}

/// The paths a source key names: `path` (one or a list), the folders of `map`, the keys of `folders` and `files`.
pub fn paths_of(key: &str, v: &serde_json::Value) -> Vec<String> {
    let strs = |v: &serde_json::Value| -> Vec<String> {
        match v {
            Value::String(s) => vec![s.clone()],
            Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            _ => vec![],
        }
    };
    match key {
        // dir: where a web source keeps the pages it downloads
        "path" | "dir" => strs(v),
        "map" => v
            .as_object()
            .map(|m| m.values().flat_map(strs).collect())
            .unwrap_or_default(),
        "folders" | "files" => v.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default(),
        _ => vec![],
    }
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('@') || name.starts_with('#')
}

/// Lays the roots added on the screen (`[{"path", "wall"}]`) over the file's: only those under a place, not
/// already roots; the rest is logged and left out.
pub fn lay_screen(cfg: &mut Table, screen: &[Value]) {
    let places = places(cfg);
    let mut all = match cfg.get("roots") {
        Some(Toml::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    let have: Vec<String> = roots(cfg).into_iter().map(|r| r.path).collect();
    for r in screen {
        let Some(path) = r["path"].as_str() else { continue };
        if !under(
            path,
            &places
                .iter()
                .map(|p| Root {
                    path: p.clone(),
                    wall: None,
                })
                .collect::<Vec<_>>(),
        ) {
            crate::extract::log(&format!(
                "screen: root {path} is not under a place kurag-sync can see; left out"
            ));
            continue;
        }
        if have.iter().any(|h| h == path) {
            continue;
        }
        let mut t = Table::new();
        t.insert("path".into(), Toml::String(path.to_string()));
        if let Some(w) = r["wall"].as_str() {
            t.insert("wall".into(), Toml::String(w.to_string()));
        }
        all.push(Toml::Table(t));
    }
    cfg.insert("roots".into(), Toml::Array(all));
}

/// What kurag-sync can see: `places` of the sources file, or else the mount points (see the module).
pub fn places(cfg: &Table) -> Vec<String> {
    if let Some(Toml::Array(a)) = cfg.get("places") {
        return a
            .iter()
            .filter_map(Toml::as_str)
            .map(|p| if p.len() > 1 { p.trim_end_matches('/') } else { p }.to_string())
            .collect();
    }
    // not the mount kurag-sync works in (its settings, .env and data), nor one inside it
    let cwd = std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    std::fs::read_to_string("/proc/self/mountinfo")
        .map(|t| {
            mount_points(&t)
                .into_iter()
                .filter(|p| !holds(p, &cwd) && !holds(&cwd, p) && Path::new(p).is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// True when folder `a` is `b` or holds it.
fn holds(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a == b || b.starts_with(&format!("{}/", a.trim_end_matches('/'))))
}

/// The data mount points of a mountinfo text: not `/` nor the system's, sorted, one per path.
fn mount_points(info: &str) -> Vec<String> {
    let mut out: Vec<String> = info
        .lines()
        .filter_map(|l| l.split(' ').nth(4))
        .map(unescape)
        .filter(|p| p != "/" && !SYSTEM.iter().any(|s| p == s || p.starts_with(&format!("{s}/"))))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// mountinfo writes space, tab, newline and backslash as `\ooo`.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 4 <= b.len()
            && let Ok(n) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 4]).unwrap_or("x"), 8)
        {
            out.push(n);
            i += 4;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The folders right inside one folder, for the screen's tree: `{"path", "dirs": [[name, files, has folders]],
/// "files", "truncated"}`; hidden ones (`.`, `@`, `#`) left out. Only under a place or a root.
pub fn list(path: &str, cfg: &Table) -> Result<Value, String> {
    let mut allowed: Vec<Root> = places(cfg).into_iter().map(|p| Root { path: p, wall: None }).collect();
    allowed.extend(roots(cfg));
    if !under(path, &allowed) {
        return Err(format!("{path} is not under a place or a root"));
    }
    let path = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    let rd = std::fs::read_dir(path).map_err(|e| format!("{path}: {e}"))?;
    let (mut subs, mut files) = (Vec::new(), 0usize);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        match e.file_type() {
            Ok(t) if t.is_dir() && !hidden(&name) => subs.push(name),
            Ok(t) if t.is_file() && !hidden(&name) => files += 1,
            _ => {}
        }
    }
    subs.sort();
    let truncated = subs.len() > MAX_LISTED;
    let dirs: Vec<Value> = subs
        .into_iter()
        .take(MAX_LISTED)
        .map(|name| {
            let (mut n, mut inner) = (0usize, false);
            if let Ok(rd) = std::fs::read_dir(Path::new(path).join(&name)) {
                for e in rd.flatten() {
                    let hid = hidden(&e.file_name().to_string_lossy());
                    match e.file_type() {
                        Ok(t) if t.is_dir() && !hid => inner = true,
                        Ok(t) if t.is_file() && !hid => n += 1,
                        _ => {}
                    }
                }
            }
            json!([name, n, inner])
        })
        .collect();
    Ok(json!({"path": path, "dirs": dirs, "files": files, "truncated": truncated}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_under_and_folders() {
        let cfg: Table = "roots = [\"/data/doc/\", {path = \"/data/private\", wall = \"p\"}]"
            .parse()
            .unwrap();
        let r = roots(&cfg);
        assert_eq!((r[0].path.as_str(), r[1].wall.as_deref()), ("/data/doc", Some("p")));
        assert!(under("/data/doc", &r) && under("/data/doc/a/b", &r) && under("/data/private/x", &r));
        assert!(!under("/data/docs", &r) && !under("/data/doc/../etc", &r) && !under("data/doc/a", &r));
        assert!(!under("/etc", &[]));
        assert_eq!(
            paths_of("map", &json!({"a": "/x", "b": ["/y", "/z"]})),
            ["/x", "/y", "/z"]
        );
        assert_eq!(paths_of("folders", &json!({"/f": "ns"})), ["/f"]);

        let dir = std::env::temp_dir().join(format!("kurag-roots-{}", std::process::id()));
        for d in ["a/b", "a/.git", "c", "@eaDir"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("a/one.md"), "x").unwrap();
        std::fs::write(dir.join("a/b/two.md"), "x").unwrap();
        let d = dir.to_string_lossy().to_string();
        let mut cfg: Table = format!("places = [\"{d}/\"]").parse().unwrap();
        assert_eq!(places(&cfg), std::slice::from_ref(&d));
        let v = list(&d, &cfg).unwrap();
        assert_eq!(v["dirs"], json!([["a", 1, true], ["c", 0, false]]));
        assert_eq!(list(&format!("{d}/a"), &cfg).unwrap()["files"], 1);
        assert!(list("/etc", &cfg).is_err());
        // screen roots: only under a place
        lay_screen(
            &mut cfg,
            &[json!({"path": format!("{d}/a"), "wall": "p"}), json!({"path": "/etc"})],
        );
        let r = roots(&cfg);
        assert_eq!((r.len(), r[0].wall.as_deref()), (1, Some("p")));
        let info = "22 1 0:1 / / rw - ext4 x rw\n23 22 0:2 / /proc rw - proc p rw\n\
            24 22 0:3 / /data/a\\040b rw - nfs n rw\n25 22 0:4 / /data rw - nfs n rw\n26 22 0:5 / /data rw - nfs n rw\n";
        assert_eq!(mount_points(info), ["/data", "/data/a b"]);
        assert!(holds("/app", "/app") && holds("/app", "/app/data") && !holds("/app", "/apps") && !holds("", "/a"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
