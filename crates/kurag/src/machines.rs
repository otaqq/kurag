//! The machines kurag's work can go to, as tasukeai sees them: for the
//! home page, what each machine is doing (a lease of kurag's, of another job, a hold) and why kurag's jobs cannot
//! use it now, with kurag's running jobs matched to the machines by the endpoints they report. Choosing machines
//! stays in tasukeai (its rules, priorities and holds); kurag shows them and can give its own lease back, after
//! which kurag-sync drops that machine at its next renew and goes on with the others.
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
            json!({"name": m, "leases": [], "holds": [], "jobs": {}, "kurag": []}),
        );
    }
    m.to_string()
}

pub struct Tasukeai {
    url: String,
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

    /// The machines, in tasukeai's order for kurag's first job, each with its leases, holds and, per kurag job,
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
            let v = json!({"job": h["job"], "note": h["note"]});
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
