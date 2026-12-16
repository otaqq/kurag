//! Sources set on the screen (docs/architecture.md, "Sources: the file and the screen"). kurag-sync reads the sources file
//! (TOML); the server never reads files. On every start kurag-sync sends its sources (the TOML, as JSON) with
//! `PUT /sources` and gets back the changes made on the screen, which it lays over its TOML. The server keeps both in
//! `DATA_DIR/server.db`: the last sources sent (the base, to show which value comes from the TOML) and one override
//! per source name, a JSON object of keys: a value sets the key, null removes it. An override for a name that is not
//! in the base is a source added on the screen.
//!
//! Roots (the folders under which a source may point) come from the sources file and from the screen: kurag-sync
//! sends its places (what it can see) with the file's roots, the screen adds roots under a place (kept here, given
//! back to kurag-sync with the overrides and with every take of asks).
//!
//! After each source of a run, kurag-sync also reports its files (`PUT /sources/<name>/files`): what each file gave
//! (ok, empty: no text, failed: not read, skipped: in no namespace folder), kept per file with when it was last read.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

pub const DB: &str = "server.db";
/// What kurag-sync can read (its source types)
const TYPES: [&str; 5] = ["git", "dir", "shelf", "shelves", "web"];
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
             CREATE TABLE IF NOT EXISTS source_override (name TEXT PRIMARY KEY, body TEXT NOT NULL, at REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS source_files (source TEXT NOT NULL, path TEXT NOT NULL, namespace TEXT,
               status TEXT NOT NULL, parts INTEGER NOT NULL DEFAULT 0, reason TEXT, read_at REAL, seen_at REAL NOT NULL,
               PRIMARY KEY (source, path));
             CREATE TABLE IF NOT EXISTS source_reports (source TEXT PRIMARY KEY, at REAL NOT NULL, complete INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS screen_roots (path TEXT PRIMARY KEY, wall TEXT, at REAL NOT NULL);
             DROP TABLE IF EXISTS folders;",
        )?;
        // added after the first release of the table: the file's modification time, for how fresh a namespace is
        let has_mtime: bool = db
            .prepare("SELECT 1 FROM pragma_table_info('source_files') WHERE name = 'mtime'")?
            .exists([])?;
        if !has_mtime {
            db.execute_batch("ALTER TABLE source_files ADD COLUMN mtime REAL")?;
        }
        Ok(Sources { db: Mutex::new(db) })
    }

    /// The tasukeai leases of the sources file as kurag-sync sent them: (url, job), in the file's order.
    pub fn tasukeai(&self) -> Result<Vec<(String, String)>, String> {
        let db = self.db.lock().unwrap();
        let (b, _) = base(&db).map_err(|e| format!("database: {e}"))?;
        Ok(b.as_ref()
            .and_then(|b| b.get("tasukeai"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|l| Some((l.get("url")?.as_str()?.to_string(), l.get("job")?.as_str()?.to_string())))
            .collect())
    }

    /// Keeps what kurag-sync sent: `{"sources": [{"name": .., ...}], "walls": [..], "roots": [{"path", "wall"}],
    /// "places": [..]}`.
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
        for k in ["walls", "roots", "places", "tasukeai"] {
            if body.get(k).is_some_and(|w| !w.is_array()) {
                return Err(format!("{k} must be a list"));
            }
        }
        let base = json!({"sources": list, "walls": body.get("walls").cloned().unwrap_or(json!([])),
            "roots": body.get("roots").cloned().unwrap_or(json!([])),
            "places": body.get("places").cloned().unwrap_or(json!([])),
            "tasukeai": body.get("tasukeai").cloned().unwrap_or(json!([]))});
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
        // folders and files only under the roots of the sources file (kurag-sync checks again)
        let roots: Vec<String> = all_roots(&db, base.as_ref())
            .map_err(|e| format!("database: {e}"))?
            .into_iter()
            .map(|r| r.path)
            .collect();
        for (k, v) in keys {
            let outside: Vec<String> = paths_of(k, v).into_iter().filter(|p| !under(p, &roots)).collect();
            if !outside.is_empty() {
                return Err(if roots.is_empty() {
                    format!("{k}: there are no roots yet, so no folder can be set here (add one on the roots screen)")
                } else {
                    format!("{k}: {} not under a root ({})", outside.join(", "), roots.join(", "))
                });
            }
        }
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

    /// One source as the screen shows it, as a `[[source]]` block of TOML (its values, the file's with the screen's
    /// changes laid over).
    pub fn toml_of(&self, name: &str) -> Result<String, String> {
        let v = self.view().map_err(|e| format!("database: {e}"))?;
        let s = v["sources"]
            .as_array()
            .and_then(|l| l.iter().find(|s| s["name"] == name))
            .ok_or_else(|| format!("no source {name}"))?;
        let mut one = Map::new();
        one.insert("name".into(), json!(name));
        if let Some(values) = s["values"].as_object() {
            one.extend(
                values
                    .iter()
                    .filter(|(_, x)| !x.is_null())
                    .map(|(k, x)| (k.clone(), x.clone())),
            );
        }
        let doc = json!({"source": [one]});
        let t = toml::Value::try_from(&doc).map_err(|e| e.to_string())?;
        toml::to_string_pretty(&t).map_err(|e| e.to_string())
    }

    /// A source edited as TOML (one `[[source]]` block, or its keys alone): kept as the screen's changes, that is the
    /// keys that differ from the file's, and null for the file's keys it no longer has.
    pub fn set_toml(&self, name: &str, text: &str) -> Result<(), String> {
        let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let t = match t.get("source") {
            Some(toml::Value::Array(a)) if t.len() == 1 => match a.as_slice() {
                [toml::Value::Table(one)] => one.clone(),
                _ => return Err("one [[source]] block".into()),
            },
            _ => t,
        };
        let mut keys = match serde_json::to_value(&t).map_err(|e| e.to_string())? {
            Value::Object(m) => m,
            _ => return Err("a table of keys".into()),
        };
        match keys.remove("name") {
            Some(Value::String(n)) if n != name => return Err(format!("name is {name} here; rename is not possible")),
            Some(Value::String(_)) | None => {}
            Some(_) => return Err("name is a string".into()),
        }
        let file: Map<String, Value> = {
            let db = self.db.lock().unwrap();
            let (base, _) = base(&db).map_err(|e| format!("database: {e}"))?;
            base.as_ref()
                .and_then(|b| find(b, name))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default()
        };
        let mut over = Map::new();
        for (k, v) in &keys {
            if file.get(k) != Some(v) {
                over.insert(k.clone(), v.clone());
            }
        }
        for k in file.keys().filter(|k| *k != "name" && !keys.contains_key(*k)) {
            over.insert(k.clone(), Value::Null);
        }
        self.set_override(name, &Value::Object(over))
    }

    /// The roots added on the screen: `[{"path", "wall"}]`.
    pub fn screen_roots(&self) -> rusqlite::Result<Vec<Value>> {
        let db = self.db.lock().unwrap();
        Ok(screen_roots(&db)?
            .into_iter()
            .map(|r| json!({"path": r.path, "wall": r.wall}))
            .collect())
    }

    /// A root added on the screen, `{"path", "wall"}`: under a place kurag-sync can see, not under a root already,
    /// with a wall the sources file names (or none); a root inside or around a walled root takes the same wall, so
    /// no folder behind a wall is offered outside it.
    pub fn add_root(&self, body: &Value) -> Result<(), String> {
        let path = body["path"].as_str().unwrap_or("").trim();
        let path = if path.len() > 1 {
            path.trim_end_matches('/')
        } else {
            path
        };
        let wall = match &body["wall"] {
            Value::Null => None,
            Value::String(w) if w.is_empty() => None,
            Value::String(w) => Some(w.clone()),
            _ => return Err("wall is a name or null".into()),
        };
        if !plain(path) || path == "/" {
            return Err("an absolute path, without . or ..".into());
        }
        let db = self.db.lock().unwrap();
        let (base, _) = base(&db).map_err(|e| format!("database: {e}"))?;
        let places = strs(base.as_ref().and_then(|b| b.get("places")));
        if places.is_empty() {
            return Err("kurag-sync has not said what it can see yet (it does when it starts)".into());
        }
        if !under(path, &places) {
            return Err(format!(
                "{path} is not under a place kurag-sync can see ({})",
                places.join(", ")
            ));
        }
        let walls = strs(base.as_ref().and_then(|b| b.get("walls")));
        if let Some(w) = &wall
            && !walls.contains(w)
        {
            return Err(format!("{w} is not a wall of the sources file ({})", walls.join(", ")));
        }
        for r in all_roots(&db, base.as_ref()).map_err(|e| format!("database: {e}"))? {
            if under(path, std::slice::from_ref(&r.path)) {
                return Err(format!("{path} is under the root {} already", r.path));
            }
            if under(&r.path, &[path.to_string()]) && r.wall != wall {
                return Err(format!(
                    "{path} holds the root {} (wall {}), so it needs the same wall",
                    r.path,
                    r.wall.as_deref().unwrap_or("none")
                ));
            }
        }
        db.execute(
            "INSERT INTO screen_roots (path, wall, at) VALUES (?1, ?2, ?3)",
            params![path, wall, now()],
        )
        .map_err(|e| format!("database: {e}"))?;
        Ok(())
    }

    /// Removes a root added on the screen, when no source set on the screen names a folder only it allows.
    pub fn remove_root(&self, path: &str) -> Result<(), String> {
        let path = if path.len() > 1 {
            path.trim_end_matches('/')
        } else {
            path
        };
        let db = self.db.lock().unwrap();
        let (base, _) = base(&db).map_err(|e| format!("database: {e}"))?;
        let rest: Vec<String> = all_roots(&db, base.as_ref())
            .map_err(|e| format!("database: {e}"))?
            .into_iter()
            .map(|r| r.path)
            .filter(|p| p != path)
            .collect();
        let mut users = Vec::new();
        let mut stmt = db
            .prepare("SELECT name, body FROM source_override ORDER BY name")
            .map_err(|e| format!("database: {e}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .and_then(|r| r.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|e| format!("database: {e}"))?;
        for (name, body) in rows {
            let Ok(Value::Object(keys)) = serde_json::from_str::<Value>(&body) else {
                continue;
            };
            if keys
                .iter()
                .flat_map(|(k, v)| paths_of(k, v))
                .any(|p| under(&p, &[path.to_string()]) && !under(&p, &rest))
            {
                users.push(name);
            }
        }
        if !users.is_empty() {
            return Err(format!("used by {} (change them first)", users.join(", ")));
        }
        let n = db
            .execute("DELETE FROM screen_roots WHERE path = ?1", [path])
            .map_err(|e| format!("database: {e}"))?;
        if n == 0 {
            return Err(format!("{path} is not a root added on the screen"));
        }
        Ok(())
    }

    /// kurag-sync's report of one source's files: `{"complete": true, "files": [{"path", "namespace", "status",
    /// "parts", "reason", "opened"}]}`. A file that was opened gets a new read time; the others keep theirs. A
    /// complete report (every file seen, not stopped by max_minutes) drops the files it no longer lists.
    pub fn set_files(&self, name: &str, body: &Value) -> Result<usize, String> {
        if !valid_name(name) {
            return Err("a source name is letters, digits, _ . -".into());
        }
        let files = body
            .get("files")
            .and_then(Value::as_array)
            .ok_or("files must be a list")?;
        let complete = body.get("complete").and_then(Value::as_bool).unwrap_or(false);
        let t = now();
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction().map_err(|e| format!("database: {e}"))?;
        {
            let mut put = tx
                .prepare(
                    "INSERT INTO source_files (source, path, namespace, status, parts, reason, read_at, seen_at, mtime)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(source, path) DO UPDATE SET namespace = excluded.namespace, status = excluded.status,
                       parts = excluded.parts, reason = excluded.reason, mtime = COALESCE(excluded.mtime, source_files.mtime),
                       read_at = COALESCE(excluded.read_at, source_files.read_at), seen_at = excluded.seen_at",
                )
                .map_err(|e| format!("database: {e}"))?;
            for f in files {
                let path = f.get("path").and_then(Value::as_str).ok_or("every file needs a path")?;
                let status = f.get("status").and_then(Value::as_str).unwrap_or("ok");
                if !["ok", "empty", "failed", "skipped"].contains(&status) {
                    return Err(format!("{path}: status is ok, empty, failed or skipped"));
                }
                let opened = f.get("opened").and_then(Value::as_bool).unwrap_or(false);
                put.execute(params![
                    name,
                    path,
                    f.get("namespace").and_then(Value::as_str),
                    status,
                    f.get("parts").and_then(Value::as_i64).unwrap_or(0),
                    f.get("reason").and_then(Value::as_str),
                    opened.then_some(t),
                    t,
                    f.get("mtime").and_then(Value::as_f64)
                ])
                .map_err(|e| format!("database: {e}"))?;
            }
            if complete {
                tx.execute(
                    "DELETE FROM source_files WHERE source = ?1 AND seen_at < ?2",
                    params![name, t],
                )
                .map_err(|e| format!("database: {e}"))?;
            }
            tx.execute(
                "INSERT INTO source_reports (source, at, complete) VALUES (?1, ?2, ?3)
                 ON CONFLICT(source) DO UPDATE SET at = excluded.at, complete = excluded.complete",
                params![name, t, complete],
            )
            .map_err(|e| format!("database: {e}"))?;
        }
        tx.commit().map_err(|e| format!("database: {e}"))?;
        Ok(files.len())
    }

    /// One source's files, the failed and empty first: `status` and `q` (part of the path) narrow them.
    pub fn files(
        &self,
        name: &str,
        status: Option<&str>,
        q: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> rusqlite::Result<Value> {
        let db = self.db.lock().unwrap();
        let like = format!(
            "%{}%",
            q.unwrap_or("")
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let filter = "source = ?1 AND (?2 IS NULL OR status = ?2) AND path LIKE ?3 ESCAPE '\\'";
        let total: i64 = db.query_row(
            &format!("SELECT count(*) FROM source_files WHERE {filter}"),
            params![name, status, like],
            |r| r.get(0),
        )?;
        let mut stmt = db.prepare(&format!(
            "SELECT path, namespace, status, parts, reason, read_at, seen_at FROM source_files WHERE {filter}
             ORDER BY CASE status WHEN 'failed' THEN 0 WHEN 'empty' THEN 1 WHEN 'skipped' THEN 2 ELSE 3 END, path
             LIMIT ?4 OFFSET ?5"
        ))?;
        let rows = stmt
            .query_map(params![name, status, like, limit as i64, offset as i64], |r| {
                Ok(json!({"path": r.get::<_, String>(0)?, "namespace": r.get::<_, Option<String>>(1)?,
                    "status": r.get::<_, String>(2)?, "parts": r.get::<_, i64>(3)?, "reason": r.get::<_, Option<String>>(4)?,
                    "read_at": r.get::<_, Option<f64>>(5)?, "seen_at": r.get::<_, f64>(6)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"total": total, "files": rows}))
    }

    /// How fresh each namespace is, from the file reports: files, when kurag-sync last saw and last read one, and
    /// the oldest and newest modification time of its files.
    pub fn freshness(&self) -> rusqlite::Result<Value> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare(
            "SELECT namespace, count(*), max(seen_at), max(read_at), min(mtime), max(mtime),
               sum(status = 'empty'), sum(status = 'failed')
             FROM source_files WHERE namespace IS NOT NULL AND namespace != '' GROUP BY namespace ORDER BY namespace",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(
                    json!({"namespace": r.get::<_, String>(0)?, "files": r.get::<_, i64>(1)?,
                    "seen_at": r.get::<_, Option<f64>>(2)?, "read_at": r.get::<_, Option<f64>>(3)?,
                    "oldest": r.get::<_, Option<f64>>(4)?, "newest": r.get::<_, Option<f64>>(5)?,
                    "empty": r.get::<_, i64>(6)?, "failed": r.get::<_, i64>(7)?}),
                )
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"namespaces": rows}))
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
        // per source: files by status, and the last report
        let mut counts: HashMap<String, Map<String, Value>> = HashMap::new();
        let mut stmt = db.prepare("SELECT source, status, count(*) FROM source_files GROUP BY source, status")?;
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })? {
            let (src, status, n) = row?;
            counts.entry(src).or_default().insert(status, json!(n));
        }
        let mut reports: HashMap<String, Value> = HashMap::new();
        let mut stmt = db.prepare("SELECT source, at, complete FROM source_reports")?;
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, bool>(2)?))
        })? {
            let (src, at, complete) = row?;
            reports.insert(src, json!({"at": at, "complete": complete}));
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
        for s in out.iter_mut() {
            let name = s["name"].as_str().unwrap_or("").to_string();
            s["files"] = json!(counts.remove(&name).unwrap_or_default());
            s["report"] = reports.remove(&name).unwrap_or(Value::Null);
        }
        // every root, and where it comes from; the screen's ones also apart, for kurag-sync to lay over its file's
        let screen = screen_roots(&db)?;
        let mut roots: Vec<Value> = file_roots(base.as_ref())
            .into_iter()
            .map(|r| json!({"path": r.path, "wall": r.wall, "from": "file"}))
            .collect();
        roots.extend(
            screen
                .iter()
                .map(|r| json!({"path": r.path, "wall": r.wall, "from": "screen"})),
        );
        let screen_roots: Vec<Value> = screen.iter().map(|r| json!({"path": r.path, "wall": r.wall})).collect();
        let places = base
            .as_ref()
            .and_then(|b| b.get("places"))
            .cloned()
            .unwrap_or(json!([]));
        Ok(
            json!({"base_at": base_at, "walls": walls, "roots": roots, "screen_roots": screen_roots,
            "places": places, "sources": out, "overrides": overrides}),
        )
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

struct Root {
    path: String,
    wall: Option<String>,
}

/// The roots of the sources file, as kurag-sync sent them.
fn file_roots(base: Option<&Value>) -> Vec<Root> {
    base.and_then(|b| b.get("roots"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let p = r.get("path").and_then(Value::as_str)?.trim_end_matches('/');
                    (!p.is_empty()).then(|| Root {
                        path: p.to_string(),
                        wall: r.get("wall").and_then(Value::as_str).map(String::from),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn screen_roots(db: &Connection) -> rusqlite::Result<Vec<Root>> {
    db.prepare("SELECT path, wall FROM screen_roots ORDER BY path")?
        .query_map([], |r| {
            Ok(Root {
                path: r.get(0)?,
                wall: r.get(1)?,
            })
        })?
        .collect()
}

/// The file's roots, then the screen's.
fn all_roots(db: &Connection, base: Option<&Value>) -> rusqlite::Result<Vec<Root>> {
    let mut all = file_roots(base);
    all.extend(screen_roots(db)?);
    Ok(all)
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Absolute, without `.` or `..`.
fn plain(path: &str) -> bool {
    let p = std::path::Path::new(path);
    p.is_absolute()
        && !p
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir))
}

/// As kurag-sync's roots.rs: absolute, no `.` or `..`, a root or under one.
fn under(path: &str, roots: &[String]) -> bool {
    if !plain(path) {
        return false;
    }
    let p = path.trim_end_matches('/');
    roots
        .iter()
        .map(|r| r.trim_end_matches('/'))
        .any(|r| p == r || r.is_empty() || p.starts_with(&format!("{r}/")))
}

/// The folders and files a source key names: `path`, the folders of `map`, the keys of `folders` and `files`.
fn paths_of(key: &str, v: &Value) -> Vec<String> {
    let strs = |v: &Value| -> Vec<String> {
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
        s.set_base(&json!({"walls": ["private"], "roots": [{"path": "/w"}], "sources": [
            {"name": "docs", "type": "dir", "path": "/d", "cron": "0 3 * * *", "namespace": "it.docs"},
            {"name": "notes", "type": "dir", "path": "/n", "namespace": "private.notes"}]}))
            .unwrap();
        s.set_override("docs", &json!({"cron": null, "every": 3600, "enabled": false}))
            .unwrap();
        assert!(s.set_override("new", &json!({"path": "/x"})).is_err()); // no type
        assert!(s.set_override("docs", &json!({"name": "other"})).is_err());
        assert!(s.set_override("docs", &json!({"enabled": "no"})).is_err());
        assert!(s.set_override("docs", &json!({"path": "/etc"})).is_err()); // not under a root
        assert!(s.set_override("docs", &json!({"folders": {"/w/../etc": "x"}})).is_err());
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
        // file reports: a complete one drops what it no longer lists; read times stay for files not opened
        s.set_files(
            "docs",
            &json!({"complete": true, "files": [
            {"path": "a.md", "namespace": "it.docs", "status": "ok", "parts": 2, "opened": true},
            {"path": "b.pdf", "namespace": "it.docs", "status": "empty", "parts": 0, "opened": true},
            {"path": "c.pdf", "status": "failed", "reason": "pdftotext failed", "opened": true}]}),
        )
        .unwrap();
        s.set_files(
            "docs",
            &json!({"complete": true, "files": [
            {"path": "a.md", "namespace": "it.docs", "status": "ok", "parts": 2, "mtime": 1000.0},
            {"path": "b.pdf", "namespace": "it.docs", "status": "empty"}]}),
        )
        .unwrap();
        let f = s.files("docs", None, None, 0, 10).unwrap();
        assert_eq!(f["total"], 2);
        assert_eq!(f["files"][0]["path"], "b.pdf"); // empty before ok
        assert!(f["files"][1]["read_at"].is_number());
        assert_eq!(s.files("docs", Some("ok"), Some("a."), 0, 10).unwrap()["total"], 1);
        assert_eq!(s.files("docs", None, Some("%"), 0, 10).unwrap()["total"], 0);
        assert!(
            s.set_files("docs", &json!({"files": [{"path": "x", "status": "bad"}]}))
                .is_err()
        );
        let v = s.view().unwrap();
        assert_eq!(v["sources"][0]["files"], json!({"empty": 1, "ok": 1}));
        assert_eq!(v["sources"][0]["report"]["complete"], true);
        let f = s.freshness().unwrap();
        assert_eq!(f["namespaces"][0]["files"], 2);
        assert_eq!(f["namespaces"][0]["newest"], 1000.0);
        assert_eq!(f["namespaces"][0]["empty"], 1);
        // a source as TOML: shown merged, saved as the keys that differ from the file's
        s.set_override("docs", &json!({"every": 60})).unwrap();
        let text = s.toml_of("docs").unwrap();
        assert!(
            text.starts_with("[[source]]\nname = \"docs\"") && text.contains("every = 60"),
            "{text}"
        );
        s.set_toml(
            "docs",
            &text
                .replace("every = 60", "every = 120")
                .replace("cron = \"0 3 * * *\"\n", ""),
        )
        .unwrap();
        assert_eq!(
            s.view().unwrap()["overrides"]["docs"],
            json!({"every": 120, "cron": null})
        );
        s.set_toml(
            "docs",
            "type = \"dir\"\npath = \"/d\"\ncron = \"0 3 * * *\"\nnamespace = \"it.docs\"",
        )
        .unwrap();
        assert!(s.view().unwrap()["overrides"].get("docs").is_none()); // the file's values: no change
        assert!(s.set_toml("docs", "name = \"other\"").is_err());
        assert!(s.set_toml("docs", "every = ").is_err());
        // roots on the screen: under a place, walls kept, removed only when unused
        assert!(s.add_root(&json!({"path": "/m/x"})).is_err()); // kurag-sync named no places yet
        s.set_base(&json!({"walls": ["private"], "places": ["/m", "/w"], "sources": [],
            "roots": [{"path": "/w"}, {"path": "/m/p/q", "wall": "private"}]}))
            .unwrap();
        assert!(s.add_root(&json!({"path": "/etc"})).is_err()); // not under a place
        assert!(s.add_root(&json!({"path": "/m/../etc"})).is_err());
        assert!(s.add_root(&json!({"path": "/w/a"})).is_err()); // under a root already
        assert!(s.add_root(&json!({"path": "/m/p"})).is_err()); // holds a walled root, no wall
        assert!(s.add_root(&json!({"path": "/m/a", "wall": "other"})).is_err()); // no such wall
        s.add_root(&json!({"path": "/m/p/", "wall": "private"})).unwrap();
        s.add_root(&json!({"path": "/m/b", "wall": null})).unwrap();
        assert_eq!(
            s.screen_roots().unwrap(),
            [
                json!({"path": "/m/b", "wall": null}),
                json!({"path": "/m/p", "wall": "private"})
            ]
        );
        let v = s.view().unwrap();
        assert_eq!(v["roots"].as_array().unwrap().len(), 4);
        assert_eq!(v["roots"][2]["from"], "screen");
        assert_eq!(v["places"], json!(["/m", "/w"]));
        s.set_override("books", &json!({"type": "dir", "path": "/m/b/books"}))
            .unwrap();
        assert!(s.remove_root("/m/b").is_err()); // books uses it
        assert!(s.remove_root("/w").is_err()); // the file's
        s.set_override("books", &json!({})).unwrap();
        s.remove_root("/m/b").unwrap();
        assert!(
            s.set_override("books", &json!({"type": "dir", "path": "/m/b/books"}))
                .is_err()
        );
        // opening an existing database adds the column only once
        drop(s);
        Sources::open(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
