//! Telling the server what this run is doing (`POST /jobs`, `PATCH /jobs/<id>`), for its dashboard: one job per
//! source of a run, one per namespace of an extraction. Progress goes out at most every 10 seconds. Reporting never
//! stops the work: when the server does not take a report, the log says so once and the job goes on unreported.
//! A job dropped without an end (the run stopped on an error) is reported as failed.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::extract::log;

const EVERY: Duration = Duration::from_secs(10);

pub struct Reporter {
    url: String,
    key: String,
    http: reqwest::blocking::Client,
    /// who started the run: cli, schedule, or a name (`--by`, `KURAG_SYNC_BY`)
    by: String,
    machine: String,
    /// off for dry runs and commands that only read
    on: bool,
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_default()
}

impl Reporter {
    pub fn new(url: &str, key: &str, by: &str, on: bool) -> Reporter {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Reporter {
            url: url.trim_end_matches('/').into(),
            key: key.into(),
            http,
            by: by.into(),
            machine: hostname(),
            on,
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    fn send(&self, method: reqwest::Method, path: &str, body: &Value) -> Result<Value, String> {
        let url = format!("{}{path}", self.url);
        let r = self
            .http
            .request(method, &url)
            .json(body)
            .header("X-API-Key", &self.key)
            .send()
            .map_err(|e| format!("{url}: {e}"))?;
        let status = r.status();
        let text = r.text().unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "HTTP {} {}",
                status.as_u16(),
                text.chars().take(200).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// Reports the start of a job; `what` holds source, namespace, unit, total, endpoints as known.
    pub fn start(&self, kind: &str, mut what: Value) -> Job<'_> {
        let mut job = Job {
            r: self,
            id: None,
            last: Instant::now(),
            ended: false,
        };
        if !self.on {
            return job;
        }
        what["kind"] = json!(kind);
        what["by"] = json!(self.by);
        what["machine"] = json!(self.machine);
        match self.send(reqwest::Method::POST, "/jobs", &what) {
            Ok(v) => job.id = v["id"].as_i64(),
            Err(e) => log(&format!("job not reported to the server: {e}")),
        }
        job
    }
}

pub struct Job<'a> {
    r: &'a Reporter,
    id: Option<i64>,
    last: Instant,
    ended: bool,
}

impl Job<'_> {
    fn patch(&mut self, body: &Value) {
        let Some(id) = self.id else { return };
        if let Err(e) = self.r.send(reqwest::Method::PATCH, &format!("/jobs/{id}"), body) {
            log(&format!("job {id}: report not taken ({e}); no more reports for it"));
            self.id = None;
        }
    }

    /// Progress: `{"done", "failed", "total", "endpoints"}` as known; sent at most every 10 seconds.
    pub fn progress(&mut self, body: Value) {
        if self.id.is_some() && self.last.elapsed() >= EVERY {
            self.last = Instant::now();
            self.patch(&body);
        }
    }

    /// The total, once known (sent at once).
    pub fn set_total(&mut self, total: usize) {
        self.patch(&json!({"total": total}));
    }

    /// The end: state done, failed or stopped, with the last counts and a message.
    pub fn end(&mut self, state: &str, mut body: Value) {
        body["state"] = json!(state);
        self.patch(&body);
        self.ended = true;
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        if !self.ended && self.id.is_some() {
            self.end(
                "failed",
                json!({"message": "the run stopped on an error (see kurag-sync's log)"}),
            );
        }
    }
}
