//! The machines kurag's work can go to, as tasukeai sees them: for the
//! home page, what each machine is doing (a lease of kurag's, of another job, a hold) and why kurag's jobs cannot
//! use it now, with kurag's running jobs matched to the machines by the endpoints they report. Choosing machines
//! stays in tasukeai (its rules, priorities and holds); kurag shows them, can give its own lease back, after
//! which kurag-sync drops that machine at its next renew and goes on with the others, and can turn a machine off for
//! its jobs (`turn_off`, holds in tasukeai).
//!
//! Which tasukeai and which jobs: the lease tables of the sources file, as kurag-sync sends them with its sources
//! (`[extract.lease]`, each source's `[source.ocr.model.lease]`), so the URL is written once (#39);
//! `TASUKEAI_URL` / `TASUKEAI_JOBS` override them.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::config::Config;

/// The machine's entry, added (in the order first seen) when new.
fn entry(machines: &mut HashMap<String, Value>, order: &mut Vec<String>, m: &str) -> String {
    if !machines.contains_key(m) {
        order.push(m.to_string());
        machines.insert(
            m.to_string(),
            json!({"name": m, "leases": [], "holds": [], "jobs": {}, "kurag": [], "off": null}),
        );
    }
    m.to_string()
}

/// How the note of a hold made by `turn_off` begins.
const OFF: &str = "kurag: off (";

/// Who turned a machine off for kurag, when and why, from the note of its hold; none for any other hold.
fn off(note: &str) -> Option<Value> {
    let (who, rest) = note.strip_prefix(OFF)?.split_once(')')?;
    let (by, at) = who.rsplit_once(", ")?;
    Some(json!({"by": by, "at": at, "note": rest.trim_start_matches(": ")}))
}

/// The time now in UTC, to the minute (by SQLite).
fn stamp() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT strftime('%Y-%m-%dT%H:%MZ', 'now')", [], |r| r.get(0)))
        .unwrap_or_default()
}

pub struct Tasukeai {
    pub url: String,
    key: Option<String>,
    /// tasukeai jobs kurag takes leases for (`[extract.lease]`, `[source.ocr.model.lease]`, ...)
    pub jobs: Vec<String>,
    http: reqwest::Client,
}

impl Tasukeai {
    /// From the environment, else from the leases kurag-sync reported (url, job); none without either.
    pub fn from(cfg: &Config, reported: &[(String, String)]) -> Option<Tasukeai> {
        let url = cfg
            .tasukeai_url
            .clone()
            .or_else(|| reported.first().map(|r| r.0.clone()))?;
        let url = url.trim_end_matches('/').to_string();
        let jobs = match &cfg.tasukeai_jobs {
            Some(j) => j.clone(),
            None => {
                let mut j: Vec<String> = Vec::new();
                for (u, job) in reported {
                    if u.trim_end_matches('/') == url && !j.contains(job) {
                        j.push(job.clone());
                    }
                }
                if j.is_empty() {
                    j = vec!["extract".into(), "ocr".into()];
                }
                j
            }
        };
        Some(Tasukeai {
            url,
            key: cfg.tasukeai_key.clone(),
            jobs,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .expect("http client"),
        })
    }

    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let r = self.http.request(method, format!("{}{path}", self.url));
        match &self.key {
            Some(k) => r.header("x-api-key", k),
            None => r,
        }
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        let res = self
            .req(reqwest::Method::GET, path)
            .send()
            .await
            .map_err(|e| format!("{path}: {e}"))?;
        if !res.status().is_success() {
            return Err(format!("{path}: tasukeai answered {}", res.status()));
        }
        res.json().await.map_err(|e| format!("{path}: {e}"))
    }

    /// The machines, by name, each with its leases, holds and, per kurag job,
    /// whether it is usable now (else why not). `running` are kurag's running jobs (`Jobs::list`).
    pub async fn view(&self, running: &[Value]) -> Result<Value, String> {
        let leases = self.get("/leases").await?;
        let holds = self.get("/holds").await?;
        // where each job is installed, and the rules that keep a machine out (#38)
        let rules = self.get("/rules").await?;
        let mut order: Vec<String> = Vec::new();
        let mut machines: HashMap<String, Value> = HashMap::new();
        let mut endpoints: Vec<(String, String)> = Vec::new(); // (endpoint, machine)
        let mut assessed = serde_json::Map::new();
        for job in &self.jobs {
            let a = self.get(&format!("/assess?job={job}")).await?;
            for (usable, list) in [(true, &a["usable"]), (false, &a["rejected"])] {
                for x in list.as_array().into_iter().flatten() {
                    let Some(m) = x["machine"].as_str() else { continue };
                    let m = entry(&mut machines, &mut order, m);
                    let endpoint = x["endpoint"].as_str().unwrap_or("").to_string();
                    if !endpoint.is_empty() {
                        endpoints.push((endpoint.trim_end_matches('/').to_string(), m.clone()));
                    }
                    assessed.insert(
                        format!("{m}\u{1f}{job}"),
                        json!({"usable": usable,
                        "reasons": x["reasons"].clone(), "endpoint": endpoint}),
                    );
                }
            }
        }
        for l in leases.as_array().into_iter().flatten() {
            let Some(m) = l["machine"].as_str() else { continue };
            let m = entry(&mut machines, &mut order, m);
            let job = l["job"].as_str().unwrap_or("");
            let mine = self.jobs.iter().any(|j| j == job);
            let v = json!({"id": l["id"], "job": job, "until": l["until"], "kurag": mine});
            machines.get_mut(&m).unwrap()["leases"].as_array_mut().unwrap().push(v);
        }
        for h in holds.as_array().into_iter().flatten() {
            let Some(m) = h["machine"].as_str() else { continue };
            let m = entry(&mut machines, &mut order, m);
            let o = off(h["note"].as_str().unwrap_or(""));
            let v = json!({"job": h["job"], "note": h["note"], "kurag": o.is_some()});
            if let Some(o) = o {
                machines.get_mut(&m).unwrap()["off"] = o;
            }
            machines.get_mut(&m).unwrap()["holds"].as_array_mut().unwrap().push(v);
        }
        for (key, v) in assessed {
            let (m, job) = key.split_once('\u{1f}').unwrap();
            machines.get_mut(m).unwrap()["jobs"][job] = v;
        }
        // kurag's running jobs report the endpoints they use: the machines behind them
        for j in running {
            for e in j["endpoints"].as_array().into_iter().flatten() {
                let e = e.as_str().unwrap_or("").trim_end_matches('/');
                for (endpoint, m) in &endpoints {
                    let list = machines.get_mut(m).unwrap()["kurag"].as_array_mut().unwrap();
                    if endpoint == e && !list.iter().any(|x| x["id"] == j["id"]) {
                        list.push(json!({"id": j["id"], "kind": j["kind"], "source": j["source"],
                            "namespace": j["namespace"]}));
                    }
                }
            }
        }
        for (m, v) in machines.iter_mut() {
            let installed: serde_json::Map<String, Value> = self
                .jobs
                .iter()
                .map(|j| {
                    let on = rules["jobs"][j]["machines"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == m));
                    (j.clone(), json!(on))
                })
                .collect();
            v["installed"] = Value::Object(installed);
            v["rules"] = json!(self.mine(&rules["machines"][m]["rules"]));
        }
        let job_rules: serde_json::Map<String, Value> = self
            .jobs
            .iter()
            .map(|j| (j.clone(), json!(self.mine(&rules["jobs"][j]["rules"]))))
            .collect();
        // by name: a card stays where it is when its machine is turned off
        order.sort();
        let list: Vec<Value> = order.iter().filter_map(|m| machines.remove(m)).collect();
        Ok(json!({"jobs": self.jobs, "machines": list, "job_rules": job_rules}))
    }

    /// The rules that apply to kurag's jobs: those for every job (`jobs` null) or naming one of them.
    fn mine(&self, rules: &Value) -> Vec<Value> {
        rules
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| match r["jobs"].as_array() {
                None => true,
                Some(js) => js.iter().any(|j| self.jobs.iter().any(|k| j == k.as_str())),
            })
            .cloned()
            .collect()
    }

    /// Turn a machine off for kurag: a hold in tasukeai for each of kurag's jobs there, with who, when and why in its note
    /// (`off` reads it back, so nothing is kept here and a hold ended in tasukeai turns the machine on). Other jobs go
    /// on; work of the same jobs sent by other tools is kept out too, since a hold is for a job, whoever asks. A lease
    /// held there is refused at its next renew.
    pub async fn turn_off(&self, machine: &str, by: &str, note: &str) -> Result<Value, String> {
        let old = self.off_holds(machine).await?;
        let mut text = format!("{OFF}{}, {})", by.replace(['(', ')'], " "), stamp());
        if !note.trim().is_empty() {
            text += &format!(": {}", note.trim());
        }
        let mut made: Vec<String> = Vec::new();
        for job in &self.jobs {
            match self.hold(machine, job, &text).await {
                Ok(id) => made.push(id),
                Err(e) => {
                    // all of the jobs or none
                    for id in &made {
                        let _ = self.unhold(id).await;
                    }
                    return Err(e);
                }
            }
        }
        for id in &old {
            self.unhold(id).await?;
        }
        Ok(json!({"machine": machine, "off": off(&text)}))
    }

    /// Turn it on again: kurag's holds there end (a hold set by hand or by another tool stays).
    pub async fn turn_on(&self, machine: &str) -> Result<Value, String> {
        for id in &self.off_holds(machine).await? {
            self.unhold(id).await?;
        }
        Ok(json!({"machine": machine, "off": null}))
    }

    async fn off_holds(&self, machine: &str) -> Result<Vec<String>, String> {
        Ok(self
            .get("/holds")
            .await?
            .as_array()
            .into_iter()
            .flatten()
            .filter(|h| h["machine"].as_str() == Some(machine) && off(h["note"].as_str().unwrap_or("")).is_some())
            .filter_map(|h| h["id"].as_str().map(String::from))
            .collect())
    }

    async fn hold(&self, machine: &str, job: &str, note: &str) -> Result<String, String> {
        let res = self
            .req(reqwest::Method::POST, "/holds")
            .json(&json!({"machine": machine, "job": job, "note": note}))
            .send()
            .await
            .map_err(|e| format!("tasukeai /holds: {e}"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        match v["id"].as_str() {
            Some(id) if status.is_success() => Ok(id.to_string()),
            _ => Err(format!(
                "tasukeai /holds: {status} {}",
                v["error"].as_str().unwrap_or("")
            )),
        }
    }

    async fn unhold(&self, id: &str) -> Result<(), String> {
        let res = self
            .req(reqwest::Method::DELETE, &format!("/holds/{id}"))
            .send()
            .await
            .map_err(|e| format!("tasukeai /holds: {e}"))?;
        if res.status().is_success() || res.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(format!("tasukeai /holds: {}", res.status()))
        }
    }

    /// Give back one of kurag's leases (a lease of another job is refused: it is not kurag's to end).
    pub async fn release(&self, id: &str) -> Result<(), String> {
        let leases = self.get("/leases").await?;
        let lease = leases
            .as_array()
            .into_iter()
            .flatten()
            .find(|l| l["id"].as_str() == Some(id))
            .ok_or_else(|| format!("no lease {id}"))?;
        if !self.jobs.iter().any(|j| Some(j.as_str()) == lease["job"].as_str()) {
            return Err(format!("lease {id} is not kurag's ({})", lease["job"]));
        }
        let res = self
            .req(reqwest::Method::DELETE, &format!("/leases/{id}"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if res.status().is_success() || res.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(format!("tasukeai answered {}", res.status()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, extract::Path, http::StatusCode};
    use std::sync::{Arc, Mutex};

    type Holds = Arc<Mutex<Vec<Value>>>;

    fn client(url: &str, jobs: &[&str]) -> Tasukeai {
        Tasukeai {
            url: url.into(),
            key: None,
            jobs: jobs.iter().map(|j| j.to_string()).collect(),
            http: reqwest::Client::new(),
        }
    }

    /// A fake tasukeai that keeps holds: one set by hand, one by another tool.
    async fn holding() -> (String, Holds) {
        let holds: Holds = Arc::new(Mutex::new(vec![
            json!({"id": "H1", "machine": "a", "job": "extract", "note": "fan"}),
            json!({"id": "H2", "machine": "a", "job": "extract", "note": "other: off (me, x)"}),
        ]));
        let (list, add, end) = (holds.clone(), holds.clone(), holds.clone());
        let app = axum::Router::new()
            .route("/leases", axum::routing::get(|| async { Json(json!([])) }))
            .route("/rules", axum::routing::get(|| async { Json(json!({})) }))
            .route(
                "/assess",
                axum::routing::get(|| async { Json(json!({"usable": [{"machine": "a"}], "rejected": []})) }),
            )
            .route(
                "/holds",
                axum::routing::get(move || async move { Json(json!(*list.lock().unwrap())) }).post(
                    move |Json(mut h): Json<Value>| async move {
                        if h["job"] == "unknown" {
                            return (StatusCode::BAD_REQUEST, Json(json!({"error": "unknown job unknown"})));
                        }
                        let mut l = add.lock().unwrap();
                        h["id"] = json!(format!("N{}", l.len()));
                        l.push(h.clone());
                        (StatusCode::CREATED, Json(h))
                    },
                ),
            )
            .route(
                "/holds/{id}",
                axum::routing::delete(move |Path(id): Path<String>| async move {
                    end.lock().unwrap().retain(|h| h["id"] != id.as_str());
                    StatusCode::NO_CONTENT
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), holds)
    }

    #[tokio::test]
    async fn a_machine_is_turned_off_and_on_by_holds_of_its_own() {
        let (url, holds) = holding().await;
        let t = client(&url, &["extract", "other-job"]);
        let n = || holds.lock().unwrap().len();
        t.turn_off("a", "me (x)", "video").await.unwrap();
        assert_eq!(n(), 4, "a hold per job");
        t.turn_off("a", "you", "").await.unwrap();
        assert_eq!(n(), 4, "turned off again: the new holds take the place of the old");
        let v = t.view(&[]).await.unwrap();
        let a = &v["machines"][0];
        assert_eq!(a["off"]["by"], "you");
        assert_eq!(a["off"]["note"], "");
        assert_eq!(
            a["holds"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|h| h["kurag"] == true)
                .count(),
            2
        );
        t.turn_on("a").await.unwrap();
        assert_eq!(n(), 2, "the holds of others stay");
        assert!(t.view(&[]).await.unwrap()["machines"][0]["off"].is_null());
        // a job tasukeai refuses: nothing is left held
        assert!(
            client(&url, &["extract", "unknown"])
                .turn_off("a", "me", "")
                .await
                .is_err()
        );
        assert_eq!(n(), 2);
    }

    #[test]
    fn who_when_and_why_are_read_from_the_note() {
        let o = off("kurag: off (a, b, 2026-01-02T03:04Z): in use (till 5)").unwrap();
        assert_eq!((&o["by"], &o["at"]), (&json!("a, b"), &json!("2026-01-02T03:04Z")));
        assert_eq!(o["note"], "in use (till 5)");
        assert!(off("other: off (me, x)").is_none() && off("fan").is_none());
    }
}
