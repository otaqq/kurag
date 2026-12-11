//! Settings: the sources file (TOML) with `<name>.local.toml` next to it, and KEY=value lines from an env file.
//! The same files and keys as txtai-kura-sync, so an existing setup moves over as it is.

use std::collections::HashMap;
use std::path::Path;

use toml::{Table, Value};

/// The config file, then `<name>.local.toml` next to it (not in git, like .env: places that should not be on
/// record). A local `[[source]]` replaces the shared one of the same name, new names are added after the shared
/// ones; local tables `[rag]`, `[text]`, `[extract]`, `[kinds]` and `[web]` replace the shared one's keys; a local `walls`
/// replaces the shared list; local `roots` are added to the shared ones (places not on record).
pub fn load(path: &Path) -> Result<Table, String> {
    let read = |p: &Path| -> Result<Table, String> {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        text.parse::<Table>().map_err(|e| format!("{}: {e}", p.display()))
    };
    let mut cfg = read(path)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sources");
    let local = path.with_file_name(format!("{stem}.local.toml"));
    if local.exists() {
        let extra = read(&local)?;
        let name_of = |s: &Value| s.get("name").and_then(Value::as_str).map(str::to_string);
        if let Some(Value::Array(more)) = extra.get("source") {
            let names: Vec<String> = more.iter().filter_map(name_of).collect();
            let mut list: Vec<Value> = match cfg.get("source") {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter(|s| !name_of(s).is_some_and(|n| names.contains(&n)))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            };
            list.extend(more.iter().cloned());
            cfg.insert("source".into(), Value::Array(list));
        }
        for name in ["rag", "text", "extract", "kinds", "web"] {
            if let Some(Value::Table(more)) = extra.get(name) {
                let table = cfg.entry(name).or_insert_with(|| Value::Table(Table::new()));
                if let Value::Table(t) = table {
                    t.extend(more.clone());
                }
            }
        }
        if let Some(w) = extra.get("walls") {
            cfg.insert("walls".into(), w.clone());
        }
        if let Some(Value::Array(more)) = extra.get("roots") {
            let mut all = match cfg.get("roots") {
                Some(Value::Array(a)) => a.clone(),
                _ => Vec::new(),
            };
            all.extend(more.iter().cloned());
            cfg.insert("roots".into(), Value::Array(all));
        }
    }
    Ok(cfg)
}

/// The tasukeai leases of the file, `{"url", "job"}` each once: `[extract.lease]` (job extract; the paper judge
/// takes the same) and each source's `[source.ocr.model.lease]` (job ocr). The server shows that tasukeai's machines
/// on its home page, so its URL is written only here. No keys.
pub fn leases(cfg: &Table) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    let mut add = |l: Option<&Value>, default: &str| {
        let Some(l) = l.and_then(Value::as_table) else { return };
        let Some(url) = l.get("url").and_then(Value::as_str) else {
            return;
        };
        let job = l.get("job").and_then(Value::as_str).unwrap_or(default);
        let v = serde_json::json!({"url": url.trim_end_matches('/'), "job": job});
        if !out.contains(&v) {
            out.push(v);
        }
    };
    add(cfg.get("extract").and_then(|x| x.get("lease")), "extract");
    for s in cfg.get("source").and_then(Value::as_array).into_iter().flatten() {
        add(
            s.get("ocr").and_then(|o| o.get("model")).and_then(|m| m.get("lease")),
            "ocr",
        );
    }
    out
}

/// What the server keeps of the sources file (`PUT /sources`): the sources, the walls, the roots, the places
/// (what kurag-sync can see, for roots added on the screen) and the tasukeai leases, as JSON.
pub fn sources_json(cfg: &Table) -> serde_json::Value {
    let list = cfg.get("source").cloned().unwrap_or(Value::Array(Vec::new()));
    let walls = cfg.get("walls").cloned().unwrap_or(Value::Array(Vec::new()));
    let roots: Vec<serde_json::Value> = crate::roots::roots(cfg)
        .into_iter()
        .map(|r| serde_json::json!({"path": r.path, "wall": r.wall}))
        .collect();
    serde_json::json!({
        "sources": serde_json::to_value(list).unwrap_or_default(),
        "walls": serde_json::to_value(walls).unwrap_or_default(),
        "roots": roots,
        "places": crate::roots::places(cfg),
        "tasukeai": leases(cfg),
    })
}

/// Lays the screen's changes (`{name: {key: value or null}}`) over the sources of the file: a value sets the key,
/// null removes it; a name the file does not have is a source added on the screen, put after the others. A key that
/// names folders or files (path, map, folders, files) is taken only when every one lies under a root of the file
/// (`roots`); otherwise the file's value stays and the log says why. Returns the names of the sources changed.
pub fn apply_screen(
    cfg: &mut Table,
    overrides: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<String>, String> {
    let mut list: Vec<Value> = match cfg.get("source") {
        Some(Value::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    let roots = crate::roots::roots(cfg);
    let mut changed = Vec::new();
    for (name, keys) in overrides {
        let keys = keys
            .as_object()
            .ok_or(format!("screen: source {name}: not an object"))?;
        if keys.is_empty() {
            continue;
        }
        let pos = list
            .iter()
            .position(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str()));
        let mut t = match pos {
            Some(i) => list[i].as_table().cloned().unwrap_or_default(),
            None => {
                let mut t = Table::new();
                t.insert("name".into(), Value::String(name.clone()));
                t
            }
        };
        for (k, v) in keys {
            if k == "name" {
                continue;
            }
            let outside: Vec<String> = crate::roots::paths_of(k, v)
                .into_iter()
                .filter(|p| !crate::roots::under(p, &roots))
                .collect();
            if !outside.is_empty() {
                crate::extract::log(&format!(
                    "screen: source {name}, {k}: {} not under the roots of the sources file; the file's value is kept",
                    outside.join(", ")
                ));
                continue;
            }
            if v.is_null() {
                t.remove(k);
            } else {
                let v = Value::try_from(v.clone()).map_err(|e| format!("screen: source {name}, {k}: {e}"))?;
                t.insert(k.clone(), v);
            }
        }
        match pos {
            Some(i) => list[i] = Value::Table(t),
            None => list.push(Value::Table(t)),
        }
        changed.push(name.clone());
    }
    cfg.insert("source".into(), Value::Array(list));
    Ok(changed)
}

/// A table of the config (empty when missing).
pub fn table<'a>(cfg: &'a Table, name: &str) -> Option<&'a Table> {
    cfg.get(name).and_then(Value::as_table)
}

pub fn string(t: Option<&Table>, key: &str) -> Option<String> {
    t?.get(key)?.as_str().map(str::to_string)
}

/// KEY=value lines; blank lines and # comments left out, quotes around values removed.
pub fn load_env(path: &Path) -> HashMap<String, String> {
    let mut env = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                env.insert(
                    k.trim().to_string(),
                    v.trim().trim_matches(|c| c == '\'' || c == '"').to_string(),
                );
            }
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leases_are_sent_once_each_without_keys() {
        let cfg: Table = toml::from_str(
            r#"
[extract.lease]
url = "https://t.example/"
key_env = "T_KEY"
[[source]]
name = "a"
[source.ocr.model.lease]
url = "https://t.example"
[[source]]
name = "b"
[source.ocr.model.lease]
url = "https://t.example"
job = "ocr"
"#,
        )
        .unwrap();
        assert_eq!(
            leases(&cfg),
            [
                serde_json::json!({"url": "https://t.example", "job": "extract"}),
                serde_json::json!({"url": "https://t.example", "job": "ocr"})
            ]
        );
        assert_eq!(sources_json(&cfg)["tasukeai"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn local_file_and_env() {
        let dir = std::env::temp_dir().join(format!("kurag-sync-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("kura.toml"),
            "roots = [\"/shared\"]\n[rag]\nurl = \"http://a\"\napi_key_env = \"K\"\n[extract]\nmodel = \"m\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("kura.local.toml"),
            "roots = [{path = \"/mine\", wall = \"w\"}]\n[rag]\nurl = \"http://b\"\n[[source]]\nname = \"a\"\nkind = \"local\"\n\
                                                    [[source]]\nname = \"c\"\n",
        )
        .unwrap();
        std::fs::write(dir.join(".env"), "# c\nK='secret'\n\nX = 1\n").unwrap();
        let mut shared = std::fs::read_to_string(dir.join("kura.toml")).unwrap();
        shared.push_str("[[source]]\nname = \"a\"\n[[source]]\nname = \"b\"\n");
        std::fs::write(dir.join("kura.toml"), shared).unwrap();
        let cfg = load(&dir.join("kura.toml")).unwrap();
        let names: Vec<&str> = cfg["source"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["b", "a", "c"]);
        assert_eq!(cfg["source"][1]["kind"].as_str(), Some("local"));
        assert_eq!(string(table(&cfg, "rag"), "url").as_deref(), Some("http://b"));
        assert_eq!(string(table(&cfg, "rag"), "api_key_env").as_deref(), Some("K"));
        assert_eq!(string(table(&cfg, "extract"), "model").as_deref(), Some("m"));
        assert_eq!(cfg["roots"].as_array().map(Vec::len), Some(2));
        let env = load_env(&dir.join(".env"));
        assert_eq!((env["K"].as_str(), env["X"].as_str()), ("secret", "1"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn screen_over_file() {
        let mut cfg: Table = "walls = [\"w\"]\nroots = [\"/p\", \"/q\"]\n[[source]]\nname = \"a\"\ntype = \"dir\"\ncron = \"0 3 * * *\"\n\
                              [source.map]\n\"x.b\" = \"/b\"\n\"x.a\" = \"/a\"\n"
            .parse()
            .unwrap();
        let sent = sources_json(&cfg);
        assert_eq!(sent["walls"], serde_json::json!(["w"]));
        // the map keeps its order on the way out
        let keys: Vec<&String> = sent["sources"][0]["map"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["x.b", "x.a"]);
        let over = serde_json::json!({
            "a": {"cron": null, "every": 60, "enabled": false},
            "n": {"type": "dir", "path": ["/p", "/q"]},
            "empty": {}
        });
        let changed = apply_screen(&mut cfg, over.as_object().unwrap()).unwrap();
        assert_eq!(changed, ["a", "n"]);
        let list = cfg["source"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].get("cron").is_none());
        assert_eq!(list[0]["every"].as_integer(), Some(60));
        assert_eq!(list[0]["enabled"].as_bool(), Some(false));
        assert_eq!(list[1]["name"].as_str(), Some("n"));
        assert_eq!(list[1]["path"].as_array().unwrap().len(), 2);
        // paths from the screen only under the roots of the file
        let mut cfg: Table = "roots = [\"/ok\"]\n[[source]]\nname = \"a\"\ntype = \"dir\"\npath = \"/old\"\n"
            .parse()
            .unwrap();
        let over = serde_json::json!({"a": {"path": "/etc", "label": "x"}, "b": {"type": "dir", "path": ["/ok/b"]}});
        apply_screen(&mut cfg, over.as_object().unwrap()).unwrap();
        let list = cfg["source"].as_array().unwrap();
        assert_eq!(list[0]["path"].as_str(), Some("/old"));
        assert_eq!(list[0]["label"].as_str(), Some("x"));
        assert_eq!(list[1]["path"][0].as_str(), Some("/ok/b"));
        assert_eq!(sources_json(&cfg)["roots"][0]["path"], "/ok");
    }
}
