//! Jobs (docs/architecture.md, "Jobs"): what kurag-sync and other clients are doing, for the dashboard. A client
//! reports a job's start (`POST /jobs`), its progress and end (`PATCH /jobs/<id>`); the server keeps them in
//! `DATA_DIR/server.db`, works out the rate and the expected end from the last reports, and marks a running job that
//! has not reported for a while as silent (its client may have died). Ended jobs are kept, the newest 500.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::sources::DB;

/// Ended jobs kept
const KEEP: i64 = 500;
/// (time, done) pairs kept per job for the rate
const SAMPLES: usize = 10;
/// A running job silent this long may have died
const SILENT: f64 = 15.0 * 60.0;
const STATES: [&str; 4] = ["running", "done", "failed", "stopped"];

pub struct Jobs {
    db: Mutex<Connection>,
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn word(v: Option<&Value>, max: usize) -> Option<String> {
    v.and_then(Value::as_str).map(|s| s.chars().take(max).collect())
}

fn count(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_i64).filter(|n| *n >= 0)
}

impl Jobs {
    pub fn open(data: &Path) -> rusqlite::Result<Jobs> {
        let _ = std::fs::create_dir_all(data);
        let db = Connection::open(data.join(DB))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS jobs (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, source TEXT, namespace TEXT,
               started_by TEXT, machine TEXT, endpoints TEXT, state TEXT NOT NULL, unit TEXT, total INTEGER,
               done INTEGER NOT NULL DEFAULT 0, failed INTEGER NOT NULL DEFAULT 0, message TEXT,
               started_at REAL NOT NULL, updated_at REAL NOT NULL, ended_at REAL, samples TEXT NOT NULL DEFAULT '[]');
             CREATE INDEX IF NOT EXISTS jobs_state ON jobs (state, started_at);",
        )?;
        Ok(Jobs { db: Mutex::new(db) })
    }

    /// A job starts: `{"kind", "source", "namespace", "by", "machine", "endpoints", "unit", "total"}`. Returns its id.
    pub fn start(&self, body: &Value) -> Result<i64, String> {
        let kind = word(body.get("kind"), 32).ok_or("kind is required (sync, extract, ocr, crawl, embed, ...)")?;
        if kind.is_empty() || !kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
            return Err("kind is lower-case letters and -".into());
        }
        let t = now();
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO jobs (kind, source, namespace, started_by, machine, endpoints, state, unit, total, started_at,
               updated_at, samples) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'running', ?7, ?8, ?9, ?9, ?10)",
            params![
                kind,
                word(body.get("source"), 100),
                word(body.get("namespace"), 200),
                word(body.get("by"), 100),
                word(body.get("machine"), 100),
                body.get("endpoints").filter(|v| v.is_array()).map(Value::to_string),
                word(body.get("unit"), 20),
                count(body.get("total")),
                t,
                json!([[t, 0]]).to_string(),
            ],
        )
        .map_err(|e| format!("database: {e}"))?;
        let id = db.last_insert_rowid();
        // keep the newest ended jobs only
        db.execute(
            "DELETE FROM jobs WHERE state != 'running' AND id NOT IN
               (SELECT id FROM jobs WHERE state != 'running' ORDER BY id DESC LIMIT ?1)",
            [KEEP],
        )
        .map_err(|e| format!("database: {e}"))?;
        Ok(id)
    }

    /// Progress or end: `{"done", "total", "failed", "state", "message", "endpoints"}` (all optional).
    /// Ok(false) when there is no such job.
    pub fn update(&self, id: i64, body: &Value) -> Result<bool, String> {
        let state = word(body.get("state"), 20);
        if let Some(s) = &state
            && !STATES.contains(&s.as_str())
        {
            return Err(format!("state is one of {}", STATES.join(", ")));
        }
        let t = now();
        let db = self.db.lock().unwrap();
        let row: Option<(i64, String)> = db
            .query_row("SELECT done, samples FROM jobs WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(|e| format!("database: {e}"))?;
        let Some((old_done, samples)) = row else {
            return Ok(false);
        };
        let done = count(body.get("done")).unwrap_or(old_done);
        let mut s: Vec<Value> = serde_json::from_str(&samples).unwrap_or_default();
        s.push(json!([t, done]));
        if s.len() > SAMPLES {
            s.drain(..s.len() - SAMPLES);
        }
        let ended = state.as_deref().is_some_and(|s| s != "running");
        db.execute(
            "UPDATE jobs SET done = ?2, total = COALESCE(?3, total), failed = COALESCE(?4, failed),
               state = COALESCE(?5, state), message = COALESCE(?6, message), endpoints = COALESCE(?7, endpoints),
               updated_at = ?8, ended_at = CASE WHEN ?9 THEN ?8 ELSE ended_at END, samples = ?10 WHERE id = ?1",
            params![
                id,
                done,
                count(body.get("total")),
                count(body.get("failed")),
                state,
                word(body.get("message"), 500),
                body.get("endpoints").filter(|v| v.is_array()).map(Value::to_string),
                t,
                ended,
                Value::Array(s).to_string(),
            ],
        )
        .map_err(|e| format!("database: {e}"))?;
        Ok(true)
    }

    /// `{"running": [...], "recent": [...]}`: every running job, and the newest `limit` ended ones.
    pub fn list(&self, limit: usize) -> rusqlite::Result<Value> {
        let db = self.db.lock().unwrap();
        let t = now();
        let row = |r: &rusqlite::Row| -> rusqlite::Result<Value> {
            let samples: Vec<Vec<f64>> = serde_json::from_str(&r.get::<_, String>(16)?).unwrap_or_default();
            let (done, total, state, updated): (i64, Option<i64>, String, f64) =
                (r.get(10)?, r.get(9)?, r.get(7)?, r.get(14)?);
            // the rate over the last reports, and the end it gives
            let rate = match (samples.first(), samples.last()) {
                (Some(a), Some(b)) if b[0] > a[0] && b[1] > a[1] => Some((b[1] - a[1]) / (b[0] - a[0])),
                _ => None,
            };
            let eta = match (rate, total) {
                (Some(r), Some(n)) if state == "running" && n > done => Some(t + (n - done) as f64 / r),
                _ => None,
            };
            let endpoints: Value = r
                .get::<_, Option<String>>(6)?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null);
            let mut m = Map::new();
            m.insert("id".into(), json!(r.get::<_, i64>(0)?));
            m.insert("kind".into(), json!(r.get::<_, String>(1)?));
            m.insert("source".into(), json!(r.get::<_, Option<String>>(2)?));
            m.insert("namespace".into(), json!(r.get::<_, Option<String>>(3)?));
            m.insert("by".into(), json!(r.get::<_, Option<String>>(4)?));
            m.insert("machine".into(), json!(r.get::<_, Option<String>>(5)?));
            m.insert("endpoints".into(), endpoints);
            m.insert("state".into(), json!(state));
            m.insert("unit".into(), json!(r.get::<_, Option<String>>(8)?));
            m.insert("total".into(), json!(total));
            m.insert("done".into(), json!(done));
            m.insert("failed".into(), json!(r.get::<_, i64>(11)?));
            m.insert("message".into(), json!(r.get::<_, Option<String>>(12)?));
            m.insert("started_at".into(), json!(r.get::<_, f64>(13)?));
            m.insert("updated_at".into(), json!(updated));
            m.insert("ended_at".into(), json!(r.get::<_, Option<f64>>(15)?));
            m.insert("rate".into(), json!(rate));
            m.insert("eta".into(), json!(eta));
            m.insert("silent".into(), json!(state == "running" && t - updated > SILENT));
            Ok(Value::Object(m))
        };
        const COLS: &str =
            "id, kind, source, namespace, started_by, machine, endpoints, state, unit, total, done, failed,
            message, started_at, updated_at, ended_at, samples";
        let running = db
            .prepare(&format!(
                "SELECT {COLS} FROM jobs WHERE state = 'running' ORDER BY started_at"
            ))?
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let recent = db
            .prepare(&format!(
                "SELECT {COLS} FROM jobs WHERE state != 'running' ORDER BY ended_at DESC LIMIT ?1"
            ))?
            .query_map([limit as i64], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"running": running, "recent": recent, "now": t}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_progress_end() {
        let dir = std::env::temp_dir().join(format!("kurag-jobs-{}", std::process::id()));
        let j = Jobs::open(&dir).unwrap();
        assert!(j.start(&json!({"kind": "Sync!"})).is_err());
        let id = j
            .start(
                &json!({"kind": "sync", "source": "docs", "by": "cli", "machine": "m", "unit": "files", "total": 100}),
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(j.update(id, &json!({"done": 50, "failed": 1})).unwrap());
        let v = j.list(10).unwrap();
        let r = &v["running"][0];
        assert_eq!(
            (r["done"].clone(), r["failed"].clone(), r["silent"].clone()),
            (json!(50), json!(1), json!(false))
        );
        assert!(r["rate"].as_f64().unwrap() > 0.0);
        assert!(r["eta"].as_f64().unwrap() > v["now"].as_f64().unwrap());
        assert!(j.update(id, &json!({"state": "nope"})).is_err());
        assert!(
            j.update(id, &json!({"done": 100, "state": "done", "message": "ok"}))
                .unwrap()
        );
        assert!(!j.update(id + 1, &json!({})).unwrap());
        let v = j.list(10).unwrap();
        assert_eq!(v["running"].as_array().unwrap().len(), 0);
        assert_eq!(v["recent"][0]["state"], "done");
        assert!(v["recent"][0]["ended_at"].is_number());
        assert!(v["recent"][0]["eta"].is_null());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
