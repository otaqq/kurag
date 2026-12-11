//! Machines leased from a tasukeai scheduler for extraction (`[extract.lease]`): `POST /spread?job=<job>&count=N`
//! takes up to N slots on the machines that are free, each lease carrying its machine's model server (`endpoint`);
//! a thread renews every lease every `renew_seconds` and drops the ones tasukeai takes back (409: its owner came
//! back, it got hot, a hold; 404: run out), so no new chunk goes there; the leases are given back when the work ends,
//! also on errors (Drop). Extraction reads the endpoints of the leases still held before every batch.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use toml::Table;

use crate::extract::log;

#[derive(Clone)]
pub struct LeaseCfg {
    pub url: String,
    pub job: String,
    pub count: usize,
    pub renew_seconds: u64,
    pub key: String,
}

impl LeaseCfg {
    /// `[extract.lease]`: url (required), job (default extract), count (4), renew_seconds (180), key_env (optional).
    pub fn from(t: &Table, env: &std::collections::HashMap<String, String>) -> Result<LeaseCfg, String> {
        let url = t
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or("[extract.lease] needs url (the tasukeai server)")?;
        let int = |k: &str, d: i64| t.get(k).and_then(|v| v.as_integer()).unwrap_or(d).max(1);
        Ok(LeaseCfg {
            url: url.trim_end_matches('/').into(),
            job: t.get("job").and_then(|v| v.as_str()).unwrap_or("extract").into(),
            count: int("count", 4) as usize,
            renew_seconds: int("renew_seconds", 180) as u64,
            key: t
                .get("key_env")
                .and_then(|v| v.as_str())
                .and_then(|k| env.get(k))
                .cloned()
                .unwrap_or_default(),
        })
    }
}

/// One lease: (id, machine, endpoint)
pub type Held = Arc<Mutex<Vec<(String, String, String)>>>;

pub struct Leases {
    cfg: Arc<LeaseCfg>,
    http: reqwest::blocking::Client,
    pub held: Held,
    stop: Arc<AtomicBool>,
    renewer: Option<std::thread::JoinHandle<()>>,
}

fn call(
    http: &reqwest::blocking::Client,
    cfg: &LeaseCfg,
    method: reqwest::Method,
    path: &str,
) -> Result<(u16, Value), String> {
    let mut req = http.request(method, format!("{}{path}", cfg.url));
    if !cfg.key.is_empty() {
        req = req.header("Authorization", format!("Bearer {}", cfg.key));
    }
    let r = req.send().map_err(|e| format!("{}{path}: {e}", cfg.url))?;
    let status = r.status().as_u16();
    let text = r.text().unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

/// Takes the free slots; Ok(None) when no machine is free (the reasons are logged).
pub fn spread(cfg: LeaseCfg) -> Result<Option<Leases>, String> {
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client");
    let (status, v) = call(
        &http,
        &cfg,
        reqwest::Method::POST,
        &format!("/spread?job={}&count={}", cfg.job, cfg.count),
    )?;
    for r in v["assessment"]["rejected"].as_array().into_iter().flatten() {
        let reasons: Vec<&str> = r["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        log(&format!(
            "not used: {}: {}",
            r["machine"].as_str().unwrap_or("?"),
            reasons.join("; ")
        ));
    }
    match status {
        409 => {
            log(&format!("no machine is free for {}", cfg.job));
            return Ok(None);
        }
        200 => {}
        s => return Err(format!("tasukeai /spread answered {s}: {v}")),
    }
    let mut list = Vec::new();
    for l in v["leases"].as_array().into_iter().flatten() {
        let (id, machine) = (l["id"].as_str().unwrap_or(""), l["machine"].as_str().unwrap_or("?"));
        match l["endpoint"].as_str() {
            Some(e) if !id.is_empty() => list.push((id.to_string(), machine.to_string(), e.to_string())),
            _ => {
                // no model server to send to: give it back at once
                log(&format!(
                    "{machine}: lease without an endpoint (the job needs endpoint = \"llm\" in tasukeai); given back"
                ));
                let _ = call(&http, &cfg, reqwest::Method::DELETE, &format!("/leases/{id}"));
            }
        }
    }
    if list.is_empty() {
        return Ok(None);
    }
    log(&format!(
        "leased: {}",
        list.iter()
            .map(|(_, m, e)| format!("{m} ({e})"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let held: Held = Arc::new(Mutex::new(list));
    let stop = Arc::new(AtomicBool::new(false));
    let cfg = Arc::new(cfg);
    let renewer = {
        let (held, stop, cfg, http) = (held.clone(), stop.clone(), cfg.clone(), http.clone());
        std::thread::spawn(move || {
            let mut waited = 0u64;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(1));
                waited += 1;
                if waited < cfg.renew_seconds {
                    continue;
                }
                waited = 0;
                let now: Vec<(String, String, String)> = held.lock().unwrap().clone();
                for (id, machine, endpoint) in now {
                    match call(&http, &cfg, reqwest::Method::POST, &format!("/leases/{id}/renew")) {
                        Ok((200, _)) => {}
                        Ok((code @ (404 | 409), v)) => {
                            let why = if code == 404 {
                                "lease ran out".to_string()
                            } else {
                                v["reasons"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join("; ")
                            };
                            log(&format!("taken out: {machine} ({endpoint}): {why}"));
                            held.lock().unwrap().retain(|(i, _, _)| *i != id);
                        }
                        // tasukeai away for a moment: keep the machine for now
                        Ok((code, v)) => log(&format!("renew {machine}: tasukeai answered {code}: {v}")),
                        Err(e) => log(&format!("renew {machine}: {e}")),
                    }
                }
            }
        })
    };
    Ok(Some(Leases {
        cfg,
        http,
        held,
        stop,
        renewer: Some(renewer),
    }))
}

impl Leases {
    pub fn endpoints(&self) -> Vec<String> {
        self.held.lock().unwrap().iter().map(|(_, _, e)| e.clone()).collect()
    }
}

impl Drop for Leases {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.renewer.take() {
            let _ = t.join();
        }
        for (id, machine, _) in self.held.lock().unwrap().drain(..) {
            if let Err(e) = call(&self.http, &self.cfg, reqwest::Method::DELETE, &format!("/leases/{id}")) {
                log(&format!("{machine}: lease {id} not given back: {e}"));
            }
        }
    }
}
