//! `GET /metrics` (docs/operations.md, "Watching it"): whether the scheduled work runs, in the Prometheus text
//! format, so that a monitoring system outside kurag can say when it does not. Nothing here needs the namespaces'
//! databases, so a scrape is cheap.
//!
//! Only what the worker's last report still has is shown: a source taken out of the sources file must not stay as a
//! failure forever.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::Value;

use crate::http::App;

/// Newest ended jobs looked at for each job's last result (jobs.rs keeps 500)
const RECENT: usize = 500;

const GAUGES: [(&str, &str); 8] = [
    (
        "kurag_worker_last_report_timestamp_seconds",
        "When the kurag-sync worker last reported (every minute while it runs)",
    ),
    (
        "kurag_schedule_last_run_timestamp_seconds",
        "When a scheduled source (kind sync) or the extraction (kind extract) last started",
    ),
    (
        "kurag_schedule_next_run_timestamp_seconds",
        "When it is due next; the time of the last report while it is due and waits to run",
    ),
    (
        "kurag_job_last_ok",
        "0 when the last ended job of a source (sync) or namespace (extract) failed, 1 when it was done or stopped",
    ),
    (
        "kurag_job_last_end_timestamp_seconds",
        "When the last job of a source or namespace ended",
    ),
    (
        "kurag_job_last_failed_items",
        "Files or chunks that failed in the last job of a source or namespace",
    ),
    ("kurag_jobs_running", "Jobs running now"),
    (
        "kurag_jobs_silent",
        "Running jobs that have not reported for 15 minutes (their client may have died)",
    ),
];

/// A label value as the text format wants it: backslash, double quote and newline escaped.
fn escape(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

/// The text of `/metrics` from the schedule's view and the jobs' list.
fn render(schedule: &Value, jobs: &Value) -> String {
    let mut series: [Vec<(String, f64)>; 8] = Default::default();
    let labels = |kind: &str, name: &str| format!("{{kind=\"{}\",name=\"{}\"}}", escape(kind), escape(name));
    if let Some(at) = schedule["worker"]["at"].as_f64() {
        series[0].push((String::new(), at));
    }
    // what the worker still has: the sources it runs, the namespaces it extracts
    let mut known = BTreeSet::new();
    let sources = schedule["sources"].as_object();
    for (name, s) in sources.into_iter().flatten() {
        if s["off"] == true {
            continue;
        }
        known.insert(("sync", name.as_str()));
        for (i, key) in [(1, "last"), (2, "next")] {
            if let Some(t) = s[key].as_f64() {
                series[i].push((labels("sync", name), t));
            }
        }
    }
    let extract = &schedule["extract"];
    for (i, key) in [(1, "last"), (2, "next")] {
        if let Some(t) = extract[key].as_f64() {
            series[i].push((labels("extract", "all"), t));
        }
    }
    for ns in extract["namespaces"].as_array().into_iter().flatten() {
        known.extend(ns.as_str().map(|ns| ("extract", ns)));
    }
    // the newest ended job of each; `recent` is newest first
    let mut last: BTreeMap<(&str, &str), &Value> = BTreeMap::new();
    for j in jobs["recent"].as_array().into_iter().flatten() {
        let kind = j["kind"].as_str().unwrap_or("");
        let name = j[if kind == "extract" { "namespace" } else { "source" }].as_str();
        let Some(name) = name.filter(|n| known.contains(&(kind, *n))) else {
            continue;
        };
        last.entry((kind, name)).or_insert(j);
    }
    for ((kind, name), j) in last {
        let l = labels(kind, name);
        series[3].push((l.clone(), if j["state"] == "failed" { 0.0 } else { 1.0 }));
        if let Some(t) = j["ended_at"].as_f64() {
            series[4].push((l.clone(), t));
        }
        series[5].push((l, j["failed"].as_f64().unwrap_or(0.0)));
    }
    let running = jobs["running"].as_array().map(Vec::as_slice).unwrap_or_default();
    series[6].push((String::new(), running.len() as f64));
    let silent = running.iter().filter(|j| j["silent"] == true).count();
    series[7].push((String::new(), silent as f64));

    let mut out = String::new();
    for ((name, help), lines) in GAUGES.iter().zip(&series) {
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} gauge");
        for (labels, v) in lines {
            let _ = writeln!(out, "{name}{labels} {v}");
        }
    }
    out
}

pub async fn metrics(State(app): State<Arc<App>>) -> Response {
    let text = tokio::task::spawn_blocking(move || -> rusqlite::Result<String> {
        Ok(render(&app.schedule.view()?, &app.jobs.list(RECENT)?))
    })
    .await;
    match text {
        Ok(Ok(text)) => (
            [(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
            text,
        )
            .into_response(),
        // a scrape that fails is seen as down, which is right: the state is not known
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("database: {e}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_last_result_of_what_is_scheduled() {
        let schedule = json!({"worker": {"at": 100.5}, "sources": {
                "docs": {"last": 10.0, "next": 20.0}, "by-hand": {"last": null, "next": null},
                "old": {"last": 1.0, "next": null, "off": true}},
            "extract": {"last": 30.0, "next": 40.0, "namespaces": ["books"]}});
        let job = |kind: &str, source: Value, ns: Value, state: &str, end: f64, failed: i64| json!({"kind": kind, "source": source, "namespace": ns, "state": state, "ended_at": end, "failed": failed});
        let jobs = json!({"running": [{"silent": true}, {"silent": false}], "recent": [
            job("sync", json!("docs"), json!("notes"), "failed", 12.0, 2),
            job("sync", json!("docs"), json!("notes"), "done", 11.0, 0),
            job("extract", Value::Null, json!("books"), "stopped", 31.0, 4),
            job("sync", json!("old"), json!("notes"), "failed", 2.0, 0),
            job("sync", json!("gone"), json!("notes"), "failed", 2.0, 0)]});
        let text = render(&schedule, &jobs);
        for line in [
            "kurag_worker_last_report_timestamp_seconds 100.5",
            "kurag_schedule_last_run_timestamp_seconds{kind=\"sync\",name=\"docs\"} 10",
            "kurag_schedule_next_run_timestamp_seconds{kind=\"sync\",name=\"docs\"} 20",
            "kurag_schedule_next_run_timestamp_seconds{kind=\"extract\",name=\"all\"} 40",
            "kurag_job_last_ok{kind=\"sync\",name=\"docs\"} 0",
            "kurag_job_last_failed_items{kind=\"sync\",name=\"docs\"} 2",
            "kurag_job_last_ok{kind=\"extract\",name=\"books\"} 1",
            "kurag_job_last_failed_items{kind=\"extract\",name=\"books\"} 4",
            "kurag_jobs_running 2",
            "kurag_jobs_silent 1",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
        assert!(!text.contains("\"old\"") && !text.contains("\"gone\"") && !text.contains("\"by-hand\""));
    }

    #[test]
    fn nothing_reported_yet() {
        let text = render(
            &json!({"worker": null, "sources": {}, "extract": null}),
            &json!({"running": [], "recent": []}),
        );
        assert!(
            text.contains("\nkurag_jobs_running 0\n")
                && !text.contains("\nkurag_worker_last_report_timestamp_seconds ")
        );
    }
}
