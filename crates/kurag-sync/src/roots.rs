//! Allowed roots (`roots` at the top of the sources file): the folders under which the screen may point a source.
//! A root is a path, or a table `{path = "...", wall = "..."}` whose folders are shown only under that wall's scope.
//! kurag-sync sends the folders under every root to the server (`PUT /folders`) so the screen can offer
//! them, and refuses a path the screen set outside every root.

use std::path::{Component, Path};

use serde_json::{Value, json};
use toml::{Table, Value as Toml};

/// Folders deeper than this under a root are not listed (symbolic links are not followed; the count below is the
/// real limit)
const DEPTH: usize = 32;
/// At most this many folders over all roots
const MAX_FOLDERS: usize = 20_000;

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

/// The folders under every root, as `{"roots": [{"path", "wall", "dirs": [[rel, files], ...], "truncated"}]}`:
/// folders only, with the number of files directly in each; hidden ones (`.`, `@`, `#`) left out.
pub fn folders(roots: &[Root]) -> Value {
    let mut left = MAX_FOLDERS;
    let mut out = Vec::new();
    for r in roots {
        let mut dirs: Vec<Value> = Vec::new();
        let mut truncated = false;
        let mut error = None;
        // depth-first, sorted, so the list reads as a tree
        let mut stack: Vec<(std::path::PathBuf, String, usize)> = vec![(r.path.clone().into(), String::new(), 0)];
        while let Some((dir, rel, depth)) = stack.pop() {
            let rd = match std::fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) => {
                    if rel.is_empty() {
                        error = Some(e.to_string());
                    }
                    continue;
                }
            };
            let (mut subs, mut files) = (Vec::new(), 0usize);
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                match e.file_type() {
                    Ok(t) if t.is_dir() && !hidden(&name) => subs.push(name),
                    Ok(t) if t.is_file() && !hidden(&name) => files += 1,
                    _ => {}
                }
            }
            dirs.push(json!([rel, files]));
            if left == 0 {
                truncated = true;
                break;
            }
            left -= 1;
            if depth >= DEPTH {
                truncated |= !subs.is_empty();
                continue;
            }
            subs.sort();
            for name in subs.into_iter().rev() {
                let child = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                stack.push((dir.join(&name), child, depth + 1));
            }
        }
        out.push(json!({"path": r.path, "wall": r.wall, "dirs": dirs, "truncated": truncated, "error": error}));
    }
    json!({"roots": out})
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
        let v = folders(&[Root {
            path: dir.to_string_lossy().into(),
            wall: None,
        }]);
        assert_eq!(v["roots"][0]["dirs"], json!([["", 0], ["a", 1], ["a/b", 1], ["c", 0]]));
        assert_eq!(v["roots"][0]["truncated"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
