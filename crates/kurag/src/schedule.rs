//! The schedule's side on the server (docs/architecture.md, "Schedule"). Whether a source is due is decided by
//! kurag-sync (`run --due`, or `work` resident), from the sources file with the screen's changes; the server keeps
//! what kurag-sync cannot know by itself and what the screen shows:
//! - run requests: "run once now" from the screen or the API, and push webhooks; `work` takes them
//!   (`POST /work/take`) and runs them;
//! - asks: short questions from the screen that need kurag-sync's reach (look at a URL, preview a draft source);
//!   `work` takes them (`POST /asks/take`, which waits for one) and answers (`PUT /asks/<id>`); the screen reads the
//!   answer (`GET /ui/asks/<id>`);
//! - the schedule as `work` last reported it (`PUT /schedule`): per source the last and the next run, and when the
//!   worker last spoke (it is alive while it reports, every minute); the same for the knowledge-graph extraction.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::sources::DB;

/// The knowledge-graph extraction among the run requests (no source: their names have no @)
pub const EXTRACT: &str = "@extract";
/// A worker that has not reported for this long is shown as not running
const ALIVE: f64 = 180.0;
/// What can be asked of kurag-sync from the screen
pub const ASKS: &[&str] = &["look", "preview", "folders"];
/// An ask not taken, or taken and not answered, within this long is given up
const ASK_WAIT: f64 = 120.0;
/// How long a take of asks waits for one (kurag-sync's client waits longer)
pub const ASK_POLL: std::time::Duration = std::time::Duration::from_secs(25);

pub struct Schedule {
    db: Mutex<Connection>,
    /// Woken when the screen asks something, for a take that waits
    pub asked: tokio::sync::Notify,
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

impl Schedule {
    pub fn open(data: &Path) -> rusqlite::Result<Schedule> {
        let _ = std::fs::create_dir_all(data);
        let db = Connection::open(data.join(DB))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS run_requests (id INTEGER PRIMARY KEY, source TEXT NOT NULL, started_by TEXT NOT NULL,
               minutes REAL, at REAL NOT NULL, taken_at REAL);
             CREATE TABLE IF NOT EXISTS schedule (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL, at REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS asks (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, body TEXT NOT NULL, at REAL NOT NULL,
               taken_at REAL, answer TEXT, answered_at REAL);",
        )?;
        Ok(Schedule {
            db: Mutex::new(db),
            asked: tokio::sync::Notify::new(),
        })
    }

    /// Asks for one run of a source; a request already waiting for it is not doubled.
    pub fn request(&self, source: &str, by: &str, minutes: Option<f64>) -> rusqlite::Result<bool> {
        let db = self.db.lock().unwrap();
        let waiting: bool = db
            .prepare("SELECT 1 FROM run_requests WHERE source = ?1 AND taken_at IS NULL")?
            .exists([source])?;
        if !waiting {
            db.execute(
                "INSERT INTO run_requests (source, started_by, minutes, at) VALUES (?1, ?2, ?3, ?4)",
                params![source, by, minutes, now()],
            )?;
        }
        // old taken requests are of no use
        db.execute("DELETE FROM run_requests WHERE taken_at < ?1", [now() - 7.0 * 86400.0])?;
        Ok(!waiting)
    }

    /// The waiting requests, now taken: `[{"source", "by", "minutes", "at"}]`.
    pub fn take(&self) -> rusqlite::Result<Value> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let list = tx
            .prepare("SELECT id, source, started_by, minutes, at FROM run_requests WHERE taken_at IS NULL ORDER BY id")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    json!({"source": r.get::<_, String>(1)?, "by": r.get::<_, String>(2)?,
                        "minutes": r.get::<_, Option<f64>>(3)?, "at": r.get::<_, f64>(4)?}),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let t = now();
        for (id, _) in &list {
            tx.execute("UPDATE run_requests SET taken_at = ?2 WHERE id = ?1", params![id, t])?;
        }
        tx.commit()?;
        Ok(Value::Array(list.into_iter().map(|(_, v)| v).collect()))
    }

    /// A question for kurag-sync: `{"kind": "look" | "preview" | "folders", ...}`. Its id.
    pub fn ask(&self, body: &Value) -> Result<i64, String> {
        let kind = body["kind"].as_str().unwrap_or("");
        if !ASKS.contains(&kind) {
            return Err(format!("kind is one of {}", ASKS.join(", ")));
        }
        let db = self.db.lock().unwrap();
        let t = now();
        // answers are read within minutes; old ones are of no use
        db.execute("DELETE FROM asks WHERE at < ?1", [t - 86400.0])
            .map_err(|e| format!("database: {e}"))?;
        db.execute(
            "INSERT INTO asks (kind, body, at) VALUES (?1, ?2, ?3)",
            params![kind, body.to_string(), t],
        )
        .map_err(|e| format!("database: {e}"))?;
        let id = db.last_insert_rowid();
        // a permit stays when no take waits now, so the next one returns at once
        self.asked.notify_one();
        Ok(id)
    }

    /// The waiting asks, now taken: `[{"id", ...body}]`. Asks nobody took within ASK_WAIT are dropped.
    pub fn take_asks(&self) -> rusqlite::Result<Value> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let t = now();
        let list = tx
            .prepare("SELECT id, body FROM asks WHERE taken_at IS NULL AND at > ?1 ORDER BY id")?
            .query_map([t - ASK_WAIT], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, _) in &list {
            tx.execute("UPDATE asks SET taken_at = ?2 WHERE id = ?1", params![id, t])?;
        }
        tx.commit()?;
        Ok(Value::Array(
            list.into_iter()
                .map(|(id, b)| {
                    let mut v: Value = serde_json::from_str(&b).unwrap_or(json!({}));
                    v["id"] = json!(id);
                    v
                })
                .collect(),
        ))
    }

    /// kurag-sync's answer to an ask (any JSON; `{"error": ...}` when it failed). False when there is no such ask.
    pub fn answer(&self, id: i64, answer: &Value) -> rusqlite::Result<bool> {
        let n = self.db.lock().unwrap().execute(
            "UPDATE asks SET answer = ?2, answered_at = ?3 WHERE id = ?1",
            params![id, answer.to_string(), now()],
        )?;
        Ok(n == 1)
    }

    /// `{"id", "kind", "state": "waiting" | "taken" | "answered" | "unanswered", "answer"}`; None when unknown.
    /// Unanswered: nobody took it within ASK_WAIT (no worker), or the worker did not answer within ASK_WAIT.
    pub fn asked(&self, id: i64) -> rusqlite::Result<Option<Value>> {
        let db = self.db.lock().unwrap();
        let row: Option<(String, f64, Option<f64>, Option<String>)> = db
            .query_row("SELECT kind, at, taken_at, answer FROM asks WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        Ok(row.map(|(kind, at, taken, answer)| {
            let t = now();
            let state = match (&answer, taken) {
                (Some(_), _) => "answered",
                (None, None) if t - at > ASK_WAIT => "unanswered",
                (None, None) => "waiting",
                (None, Some(tk)) if t - tk > ASK_WAIT => "unanswered",
                (None, Some(_)) => "taken",
            };
            let answer = answer
                .and_then(|a| serde_json::from_str::<Value>(&a).ok())
                .unwrap_or(Value::Null);
            json!({"id": id, "kind": kind, "state": state, "answer": answer})
        }))
    }

    /// The worker's report: `{"machine", "sources": {name: {"last", "next"}}, "extract": {"cron", ..., "last", "next"}}`.
    pub fn set(&self, body: &Value) -> Result<(), String> {
        if !body.get("sources").is_some_and(Value::is_object) {
            return Err("sources must be an object of {last, next} by name".into());
        }
        self.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO schedule (id, body, at) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET body = excluded.body, at = excluded.at",
                params![body.to_string(), now()],
            )
            .map_err(|e| format!("database: {e}"))?;
        Ok(())
    }

    /// `{"worker": {"machine", "at", "alive"} | null, "sources": {name: {"last", "next", "queued"}},
    /// "extract": {"cron", "every", "at", "minutes", "namespaces", "last", "next", "queued"} | null}`
    pub fn view(&self) -> rusqlite::Result<Value> {
        let db = self.db.lock().unwrap();
        let row: Option<(String, f64)> = db
            .query_row("SELECT body, at FROM schedule WHERE id = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let (mut sources, mut extract, worker) = match row {
            Some((body, at)) => {
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                (
                    v.get("sources").cloned().unwrap_or(json!({})),
                    v.get("extract").cloned().unwrap_or(Value::Null),
                    json!({"machine": v.get("machine"), "at": at, "alive": now() - at < ALIVE}),
                )
            }
            None => (json!({}), Value::Null, Value::Null),
        };
        let mut stmt =
            db.prepare("SELECT source, count(*) FROM run_requests WHERE taken_at IS NULL GROUP BY source")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (src, n) = row?;
            if src == EXTRACT {
                if extract.is_object() {
                    extract["queued"] = json!(n);
                }
                continue;
            }
            if !sources.get(&src).is_some_and(Value::is_object) {
                sources[&src] = json!({});
            }
            sources[&src]["queued"] = json!(n);
        }
        Ok(json!({"worker": worker, "sources": sources, "extract": extract}))
    }
}

/// HMAC-SHA256 (RFC 2104), as Forgejo, Gitea and GitHub sign webhook bodies.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let pad = |b: u8| k.iter().map(|x| x ^ b).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// The repository URLs a push webhook names (clone and web URLs), without `.git` and a trailing `/`.
pub fn hook_urls(body: &Value) -> Vec<String> {
    let r = &body["repository"];
    ["clone_url", "html_url", "ssh_url", "url"]
        .iter()
        .filter_map(|k| r.get(*k).and_then(Value::as_str))
        .map(plain_url)
        .collect()
}

pub fn plain_url(u: &str) -> String {
    u.trim_end_matches('/').trim_end_matches(".git").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_report() {
        let dir = std::env::temp_dir().join(format!("kurag-schedule-{}", std::process::id()));
        let s = Schedule::open(&dir).unwrap();
        assert!(s.request("docs", "screen", Some(3.0)).unwrap());
        assert!(!s.request("docs", "hook", None).unwrap()); // already waiting
        assert_eq!(s.view().unwrap()["sources"]["docs"]["queued"], 1);
        let taken = s.take().unwrap();
        assert_eq!(taken[0]["source"], "docs");
        assert_eq!(taken[0]["minutes"], 3.0);
        assert_eq!(s.take().unwrap(), json!([]));
        assert!(s.set(&json!({"sources": 1})).is_err());
        s.set(&json!({"machine": "m", "sources": {"docs": {"last": 1.0, "next": 2.0}}}))
            .unwrap();
        let v = s.view().unwrap();
        assert_eq!(v["worker"]["alive"], true);
        assert_eq!(v["sources"]["docs"]["next"], 2.0);
        assert!(v["extract"].is_null()); // no [extract] in the sources file
        s.set(&json!({"sources": {}, "extract": {"cron": "0 3 * * *", "last": null, "next": 5.0}}))
            .unwrap();
        s.request(EXTRACT, "screen", None).unwrap();
        let v = s.view().unwrap();
        assert_eq!(
            (&v["extract"]["next"], &v["extract"]["queued"]),
            (&json!(5.0), &json!(1))
        );
        assert!(v["sources"].get(EXTRACT).is_none());
        assert_eq!(s.take().unwrap()[0]["source"], EXTRACT);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn asks() {
        let dir = std::env::temp_dir().join(format!("kurag-asks-{}", std::process::id()));
        let s = Schedule::open(&dir).unwrap();
        assert!(s.ask(&json!({"kind": "fly"})).is_err());
        let id = s.ask(&json!({"kind": "look", "url": "https://example.org/"})).unwrap();
        assert_eq!(s.asked(id).unwrap().unwrap()["state"], "waiting");
        let taken = s.take_asks().unwrap();
        assert_eq!(
            (taken[0]["id"].as_i64(), taken[0]["url"].as_str()),
            (Some(id), Some("https://example.org/"))
        );
        assert_eq!(s.take_asks().unwrap(), json!([]));
        assert_eq!(s.asked(id).unwrap().unwrap()["state"], "taken");
        assert!(s.answer(id, &json!({"feeds": []})).unwrap());
        let v = s.asked(id).unwrap().unwrap();
        assert_eq!(
            (v["state"].as_str(), v["answer"]["feeds"].is_array()),
            (Some("answered"), true)
        );
        assert!(!s.answer(id + 1, &json!({})).unwrap() && s.asked(id + 1).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hmac_and_urls() {
        // RFC 4231, test case 2
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        let body =
            json!({"repository": {"clone_url": "https://git.example/a/B.git", "html_url": "https://git.example/a/B"}});
        assert_eq!(hook_urls(&body), ["https://git.example/a/b", "https://git.example/a/b"]);
    }
}
