//! Sources set on the screen (docs/architecture.md, "Sources on the screen"). kurag-sync reads the sources file
//! (TOML); the server never reads files. On every start kurag-sync sends its sources (the TOML, as JSON) with
//! `PUT /sources` and gets back the changes made on the screen, which it lays over its TOML. The server keeps both in
//! `DATA_DIR/server.db`: the last sources sent (the base, to show which value comes from the TOML) and one override
//! per source name, a JSON object of keys: a value sets the key, null removes it. An override for a name that is not
//! in the base is a source added on the screen.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

pub const DB: &str = "server.db";
/// What kurag-sync can read (its source types)
const TYPES: [&str; 4] = ["git", "dir", "shelf", "shelves"];
/// Largest override, in bytes of JSON
const MAX_OVERRIDE: usize = 64 * 1024;

pub struct Sources {
    db: Mutex<Connection>,
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 100 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= 64 && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Sources {
    pub fn open(data: &Path) -> rusqlite::Result<Sources> {
        let _ = std::fs::create_dir_all(data);
        let db = Connection::open(data.join(DB))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS sources_base (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL, at REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS source_override (name TEXT PRIMARY KEY, body TEXT NOT NULL, at REAL NOT NULL);",
        )?;
        Ok(Sources { db: Mutex::new(db) })
    }

    /// Keeps what kurag-sync sent: `{"sources": [{"name": .., ...}], "walls": [..]}`.
    pub fn set_base(&self, body: &Value) -> Result<(), String> {
        let list = body
            .get("sources")
            .and_then(Value::as_array)
            .ok_or("sources must be a list")?;
        for s in list {
            let name = s.get("name").and_then(Value::as_str).unwrap_or("");
            if !s.is_object() || !valid_name(name) {
                return Err(format!(
                    "every source needs a name of letters, digits, _ . - (got {name:?})"
                ));
            }
        }
        if body.get("walls").is_some_and(|w| !w.is_array()) {
            return Err("walls must be a list".into());
        }
        let base = json!({"sources": list, "walls": body.get("walls").cloned().unwrap_or(json!([]))});
        self.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO sources_base (id, body, at) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET body = excluded.body, at = excluded.at",
                params![base.to_string(), now()],
            )
            .map_err(|e| format!("database: {e}"))?;
        Ok(())
    }

    /// Replaces the override of one source (an empty one removes it).
    pub fn set_override(&self, name: &str, body: &Value) -> Result<(), String> {
        if !valid_name(name) {
            return Err("a source name is letters, digits, _ . -".into());
        }
        let keys = body.as_object().ok_or("the override is an object of keys")?;
        for (k, v) in keys {
            if !valid_key(k) || k == "name" {
                return Err(format!("{k:?} cannot be set here"));
            }
            if k == "enabled" && !(v.is_boolean() || v.is_null()) {
                return Err("enabled is true or false".into());
            }
        }
        if body.to_string().len() > MAX_OVERRIDE {
            return Err("override too large".into());
        }
        let db = self.db.lock().unwrap();
        let (base, _) = base(&db).map_err(|e| format!("database: {e}"))?;
        let in_base = base.as_ref().is_some_and(|b| find(b, name).is_some());
        if !in_base && !keys.is_empty() {
            // a source added on the screen: kurag-sync must be able to read it
            match keys.get("type").and_then(Value::as_str) {
                Some(t) if TYPES.contains(&t) => {}
                _ => return Err(format!("a new source needs a type: {}", TYPES.join(", "))),
            }
        }
        if keys.is_empty() {
            db.execute("DELETE FROM source_override WHERE name = ?1", [name])
        } else {
            db.execute(
                "INSERT INTO source_override (name, body, at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(name) DO UPDATE SET body = excluded.body, at = excluded.at",
                params![name, body.to_string(), now()],
            )
        }
        .map_err(|e| format!("database: {e}"))?;
        Ok(())
    }

    /// The base, the overrides, and every source with each key's value and where it comes from.
    pub fn view(&self) -> rusqlite::Result<Value> {
        let db = self.db.lock().unwrap();
        let (base, base_at) = base(&db)?;
        let mut over: Vec<(String, Map<String, Value>, f64)> = Vec::new();
        let mut stmt = db.prepare("SELECT name, body, at FROM source_override ORDER BY name")?;
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?))
        })? {
            let (name, body, at) = row?;
            if let Ok(Value::Object(m)) = serde_json::from_str(&body) {
                over.push((name, m, at));
            }
        }
        let walls: Vec<String> = base
            .as_ref()
            .and_then(|b| b.get("walls"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|w| w.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let base_list: Vec<Map<String, Value>> = base
            .as_ref()
            .and_then(|b| b.get("sources"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|s| s.as_object().cloned()).collect())
            .unwrap_or_default();
        let overrides: Map<String, Value> = over
            .iter()
            .map(|(n, m, _)| (n.clone(), Value::Object(m.clone())))
            .collect();
        let at: HashMap<&str, f64> = over.iter().map(|(n, _, a)| (n.as_str(), *a)).collect();
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for s in &base_list {
            let name = s.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let o = overrides.get(&name).and_then(Value::as_object);
            out.push(describe(&name, Some(s), o, at.get(name.as_str()).copied(), &walls));
            seen.push(name);
        }
        for (name, m, a) in &over {
            if !seen.contains(name) {
                out.push(describe(name, None, Some(m), Some(*a), &walls));
            }
        }
        Ok(json!({"base_at": base_at, "walls": walls, "sources": out, "overrides": overrides}))
    }
}

fn base(db: &Connection) -> rusqlite::Result<(Option<Value>, Option<f64>)> {
    let row: Option<(String, f64)> = db
        .query_row("SELECT body, at FROM sources_base WHERE id = 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    Ok(match row {
        Some((body, at)) => (serde_json::from_str(&body).ok(), Some(at)),
        None => (None, None),
    })
}

fn find<'a>(base: &'a Value, name: &str) -> Option<&'a Value> {
    base.get("sources")?
        .as_array()?
        .iter()
        .find(|s| s.get("name").and_then(Value::as_str) == Some(name))
}

/// The source with the override laid over the TOML: a value sets a key, null removes it.
pub fn merge(toml: Option<&Map<String, Value>>, over: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut m = toml.cloned().unwrap_or_default();
    for (k, v) in over.into_iter().flatten() {
        if v.is_null() {
            m.remove(k);
        } else {
            m.insert(k.clone(), v.clone());
        }
    }
    m
}

/// The wall a source sends behind (the first segment of a namespace it names, when that is a wall), as kurag-sync
/// decides it: its namespace, the namespaces of its map, its prefix.
pub fn wall(src: &Map<String, Value>, walls: &[String]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for k in ["namespace", "prefix"] {
        if let Some(v) = src.get(k).and_then(Value::as_str) {
            names.push(v);
        }
    }
    if let Some(map) = src.get("map").and_then(Value::as_object) {
        names.extend(map.keys().map(String::as_str));
    }
    names
        .iter()
        .filter_map(|n| n.split('.').next())
        .find_map(|first| walls.iter().find(|w| *w == first).cloned())
}

fn describe(
    name: &str,
    toml: Option<&Map<String, Value>>,
    over: Option<&Map<String, Value>>,
    at: Option<f64>,
    walls: &[String],
) -> Value {
    let merged = merge(toml, over);
    let mut keys = Vec::new();
    let mut order: Vec<&String> = toml.map(|t| t.keys().collect()).unwrap_or_default();
    for k in over.into_iter().flat_map(|o| o.keys()) {
        if !order.contains(&k) {
            order.push(k);
        }
    }
    for k in order {
        if k == "name" {
            continue;
        }
        let t = toml.and_then(|t| t.get(k));
        let from = match over.and_then(|o| o.get(k)) {
            Some(Value::Null) => "removed",
            Some(_) => "screen",
            None => "toml",
        };
        keys.push(json!({"key": k, "value": merged.get(k), "toml": t, "from": from}));
    }
    json!({
        "name": name,
        "in_toml": toml.is_some(),
        "changed": over.is_some_and(|o| !o.is_empty()),
        "at": at,
        "wall": wall(&merged, walls),
        "values": merged,
        "keys": keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_override_and_view() {
        let dir = std::env::temp_dir().join(format!("kurag-sources-{}", std::process::id()));
        let s = Sources::open(&dir).unwrap();
        s.set_base(&json!({"walls": ["private"], "sources": [
            {"name": "docs", "type": "dir", "path": "/d", "cron": "0 3 * * *", "namespace": "it.docs"},
            {"name": "notes", "type": "dir", "path": "/n", "namespace": "private.notes"}]}))
            .unwrap();
        s.set_override("docs", &json!({"cron": null, "every": 3600, "enabled": false}))
            .unwrap();
        assert!(s.set_override("new", &json!({"path": "/x"})).is_err()); // no type
        assert!(s.set_override("docs", &json!({"name": "other"})).is_err());
        assert!(s.set_override("docs", &json!({"enabled": "no"})).is_err());
        s.set_override("web", &json!({"type": "dir", "path": "/w"})).unwrap();
        let v = s.view().unwrap();
        let list = v["sources"].as_array().unwrap();
        let names: Vec<&str> = list.iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["docs", "notes", "web"]);
        let docs = &list[0];
        assert_eq!(docs["values"]["every"], 3600);
        assert!(docs["values"].get("cron").is_none());
        let from = |k: &str| docs["keys"].as_array().unwrap().iter().find(|x| x["key"] == k).unwrap()["from"].clone();
        assert_eq!(
            (from("path"), from("cron"), from("every")),
            (json!("toml"), json!("removed"), json!("screen"))
        );
        assert_eq!(list[1]["wall"], "private");
        assert_eq!(list[2]["in_toml"], false);
        // an empty override is a reset
        s.set_override("docs", &json!({})).unwrap();
        assert_eq!(s.view().unwrap()["sources"][0]["changed"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
