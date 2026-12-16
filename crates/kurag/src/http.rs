//! The HTTP API (version 1, see docs/design.md "API"). Every route but `/health` and the graph view (`/ui`, own login) needs the `X-API-Key` header.
//! Database work runs on the blocking thread pool; embedding calls run before a namespace is locked.

use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use kurag_core::{ids, types::*};
use serde_json::{Map, Value, json};

use crate::config::Config;
use crate::embed::Embedder;
use crate::store::{self, Namespace, Store};
use crate::{kg, search};

pub struct App {
    pub cfg: Config,
    pub store: Store,
    pub embed: Embedder,
    pub sources: crate::sources::Sources,
    pub jobs: crate::jobs::Jobs,
    pub schedule: crate::schedule::Schedule,
    pub usage: crate::usage::Usage,
}

type S = State<Arc<App>>;

pub enum ApiError {
    Status(StatusCode, String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let ApiError::Status(code, detail) = self;
        (code, Json(json!({"detail": detail}))).into_response()
    }
}

impl From<store::Error> for ApiError {
    fn from(e: store::Error) -> Self {
        match e {
            store::Error::Bad(m) => ApiError::Status(StatusCode::BAD_REQUEST, m),
            store::Error::Db(e) => ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR, format!("database: {e}")),
            store::Error::Io(e) => ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR, format!("files: {e}")),
            store::Error::Backend(e) => ApiError::Status(StatusCode::BAD_GATEWAY, format!("vector index: {e}")),
        }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        store::Error::Db(e).into()
    }
}

type Answer<T> = Result<Json<T>, ApiError>;

fn not_found(what: String) -> ApiError {
    ApiError::Status(StatusCode::NOT_FOUND, what)
}

fn checked<T: Check>(req: T) -> Result<T, ApiError> {
    req.check()
        .map_err(|m| ApiError::Status(StatusCode::UNPROCESSABLE_ENTITY, m))?;
    Ok(req)
}

/// Runs database work off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR, format!("task: {e}")))?
}

pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn auth(State(app): S, req: Request, next: Next) -> Response {
    let key = req.headers().get("x-api-key").map(|v| v.as_bytes()).unwrap_or_default();
    if !same(key, app.cfg.api_key.as_bytes()) {
        return ApiError::Status(StatusCode::UNAUTHORIZED, "bad api key".into()).into_response();
    }
    next.run(req).await
}

pub fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/namespaces", get(namespaces))
        .route("/upsert", post(upsert))
        .route("/delete", post(delete))
        .route("/search", post(search_route))
        .route("/kg/upsert", post(kg_upsert))
        .route("/kg/todo", post(kg_todo))
        .route("/chunks", post(chunks))
        .route("/kg/delete", post(kg_delete))
        .route("/kg/search", post(kg_search))
        .route("/rebuild", post(rebuild))
        .route("/unused", get(unused))
        .route("/sources", get(sources_view).put(sources_base))
        .route("/sources/{name}", put(source_override).delete(source_reset))
        .route("/sources/{name}/files", get(source_files).put(source_files_report))
        .route("/jobs", get(jobs_list).post(job_start))
        .route("/jobs/{id}", patch(job_update))
        .route("/freshness", get(freshness))
        .route("/sources/{name}/run", post(source_run_api))
        .route("/extract/run", post(extract_run_api))
        .route("/work/take", post(work_take))
        .route("/schedule", get(schedule_view).put(schedule_report))
        .route("/asks/take", post(asks_take))
        .route("/asks/{id}", put(ask_answer))
        .route_layer(middleware::from_fn_with_state(app.clone(), auth));
    #[allow(unused_mut)]
    let mut routes = Router::new()
        .route("/health", get(health))
        .route("/metrics", get(crate::metrics::metrics))
        .route("/hooks/forgejo", post(hook_forgejo))
        .merge(api);
    #[cfg(feature = "ui")]
    if let Some(ui) = crate::ui::router(app.clone()) {
        routes = routes.merge(ui);
    }
    routes.with_state(app)
}

/// The sources view with the schedule (last and next run, queued requests, the worker) per source.
fn sources_full(app: &App) -> Result<Value, ApiError> {
    let mut v = app.sources.view()?;
    let sched = app.schedule.view()?;
    if let Some(list) = v["sources"].as_array_mut() {
        for s in list {
            let name = s["name"].as_str().unwrap_or("").to_string();
            s["schedule"] = sched["sources"].get(&name).cloned().unwrap_or(json!({}));
        }
    }
    v["worker"] = sched["worker"].clone();
    Ok(v)
}

/// A source's name, if the sources (the file and the screen's changes) have it.
fn known_source(app: &App, name: &str) -> Result<(), ApiError> {
    let v = app.sources.view()?;
    let found = v["sources"].as_array().into_iter().flatten().any(|s| s["name"] == name);
    if found {
        Ok(())
    } else {
        Err(not_found(format!("no source {name}")))
    }
}

#[derive(serde::Deserialize, Default)]
pub(crate) struct RunBody {
    minutes: Option<f64>,
}

/// Run one source once, now: queued for kurag-sync `work` (it takes it within a minute).
async fn source_run_api(State(app): S, Path(name): Path<String>, body: Option<Json<RunBody>>) -> Answer<Value> {
    let minutes = body.and_then(|b| b.0.minutes);
    blocking(move || {
        known_source(&app, &name)?;
        let queued = app.schedule.request(&name, "api", minutes.filter(|m| *m > 0.0))?;
        Ok(Json(json!({"queued": queued})))
    })
    .await
}

/// The same from the screen (its login), started by "screen".
pub(crate) async fn source_run_ui(
    State(app): S,
    Path(name): Path<String>,
    body: Option<Json<RunBody>>,
) -> Answer<Value> {
    let minutes = body.and_then(|b| b.0.minutes);
    blocking(move || {
        known_source(&app, &name)?;
        app.schedule.request(&name, "screen", minutes.filter(|m| *m > 0.0))?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// Queues one run of the knowledge-graph extraction: 404 while kurag-sync `work` reports none.
fn request_extract(app: &App, by: &str, body: Option<Json<RunBody>>) -> Result<bool, ApiError> {
    if app.schedule.view()?["extract"].is_null() {
        return Err(not_found("no [extract] in the sources file".into()));
    }
    let minutes = body.and_then(|b| b.0.minutes).filter(|m| *m > 0.0);
    Ok(app.schedule.request(crate::schedule::EXTRACT, by, minutes)?)
}

/// Run the knowledge-graph extraction once, now: queued for kurag-sync `work`, as a source's run is.
async fn extract_run_api(State(app): S, body: Option<Json<RunBody>>) -> Answer<Value> {
    blocking(move || Ok(Json(json!({"queued": request_extract(&app, "api", body)?})))).await
}

/// The same from the screen, started by "screen"; answers the schedule.
pub(crate) async fn extract_run_ui(State(app): S, body: Option<Json<RunBody>>) -> Answer<Value> {
    blocking(move || {
        request_extract(&app, "screen", body)?;
        Ok(Json(app.schedule.view()?))
    })
    .await
}

/// kurag-sync `work` takes the waiting requests.
async fn work_take(State(app): S) -> Answer<Value> {
    blocking(move || Ok(Json(json!({"requests": app.schedule.take()?})))).await
}

/// kurag-sync `work` takes the waiting asks, with the roots added on the screen. When none waits, the answer waits
/// for one (up to ASK_POLL), so the screen gets an answer at once without kurag-sync asking every second.
async fn asks_take(State(app): S) -> Answer<Value> {
    let until = tokio::time::Instant::now() + crate::schedule::ASK_POLL;
    loop {
        let a = app.clone();
        let asks = blocking(move || Ok(a.schedule.take_asks()?)).await?;
        if asks.as_array().is_some_and(|l| !l.is_empty())
            || tokio::time::timeout_at(until, app.schedule.asked.notified())
                .await
                .is_err()
        {
            let a = app.clone();
            let roots = blocking(move || Ok(a.sources.screen_roots()?)).await?;
            return Ok(Json(json!({"asks": asks, "roots": roots})));
        }
    }
}

/// kurag-sync's answer to an ask.
async fn ask_answer(State(app): S, Path(id): Path<i64>, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        if !app.schedule.answer(id, &body)? {
            return Err(not_found(format!("no ask {id}")));
        }
        Ok(Json(json!({"ok": true})))
    })
    .await
}

/// The screen asks kurag-sync something (look at a URL, preview a draft source): `{"id"}`.
pub(crate) async fn ask_ui(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        let id = app.schedule.ask(&body).map_err(unprocessable)?;
        Ok(Json(json!({"id": id})))
    })
    .await
}

/// The state of an ask and, once there, kurag-sync's answer.
pub(crate) async fn asked_ui(State(app): S, Path(id): Path<i64>) -> Answer<Value> {
    blocking(move || {
        app.schedule
            .asked(id)?
            .map(Json)
            .ok_or_else(|| not_found(format!("no ask {id}")))
    })
    .await
}

pub(crate) async fn schedule_view(State(app): S) -> Answer<Value> {
    blocking(move || Ok(Json(app.schedule.view()?))).await
}

/// kurag-sync `work` reports the last and next run of every source, every minute.
async fn schedule_report(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        app.schedule.set(&body).map_err(unprocessable)?;
        Ok(Json(json!({"ok": true})))
    })
    .await
}

/// A push webhook from Forgejo, Gitea or GitHub, signed with HOOK_SECRET (HMAC-SHA256 of the body): the git
/// sources whose url is the pushed repository are queued to run now. 404 without HOOK_SECRET.
async fn hook_forgejo(State(app): S, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(secret) = app.cfg.hook_secret.clone() else {
        return not_found("no hooks (HOOK_SECRET is not set)".into()).into_response();
    };
    let sig = ["x-forgejo-signature", "x-gitea-signature", "x-hub-signature-256"]
        .iter()
        .find_map(|h| headers.get(*h).and_then(|v| v.to_str().ok()))
        .map(|s| s.trim_start_matches("sha256=").to_lowercase())
        .unwrap_or_default();
    let want: String = crate::schedule::hmac_sha256(secret.as_bytes(), &body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !same(sig.as_bytes(), want.as_bytes()) {
        return ApiError::Status(StatusCode::UNAUTHORIZED, "bad signature".into()).into_response();
    }
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return ApiError::Status(StatusCode::BAD_REQUEST, "not JSON".into()).into_response();
    };
    let urls = crate::schedule::hook_urls(&payload);
    let result = blocking(move || {
        let v = app.sources.view()?;
        let mut queued = Vec::new();
        for s in v["sources"].as_array().into_iter().flatten() {
            let vals = &s["values"];
            let git = vals["type"] == "git" && vals["enabled"] != false;
            let url = vals["url"].as_str().map(crate::schedule::plain_url);
            if git && url.is_some_and(|u| urls.contains(&u)) {
                let name = s["name"].as_str().unwrap_or("").to_string();
                app.schedule.request(&name, "hook", None)?;
                queued.push(name);
            }
        }
        Ok(Json(json!({"queued": queued})))
    })
    .await;
    result.into_response()
}

/// Every source: the TOML kurag-sync sent, the changes made on the screen, and the two laid over each other.
pub(crate) async fn sources_view(State(app): S) -> Answer<Value> {
    blocking(move || Ok(Json(sources_full(&app)?))).await
}

/// kurag-sync's sources (its TOML, as JSON); answers with the view, so it gets the screen's changes in one call.
async fn sources_base(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        app.sources.set_base(&body).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// The screen's changes to one source: an object of keys, a value sets a key, null removes it.
pub(crate) async fn source_override(State(app): S, Path(name): Path<String>, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        app.sources.set_override(&name, &body).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// One source as TOML (`{"toml"}`), merged as the screen shows it.
pub(crate) async fn source_toml(State(app): S, Path(name): Path<String>) -> Answer<Value> {
    blocking(move || {
        let text = app.sources.toml_of(&name).map_err(not_found)?;
        Ok(Json(json!({"toml": text})))
    })
    .await
}

/// One source edited as TOML (`{"toml"}`): the keys that differ from the file's become the screen's changes.
pub(crate) async fn source_toml_set(State(app): S, Path(name): Path<String>, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        let text = body["toml"]
            .as_str()
            .ok_or_else(|| unprocessable("toml is text".into()))?;
        app.sources.set_toml(&name, text).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// Back to the TOML (a source added on the screen is gone).
pub(crate) async fn source_reset(State(app): S, Path(name): Path<String>) -> Answer<Value> {
    blocking(move || {
        app.sources.set_override(&name, &json!({})).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

async fn job_start(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        let id = app.jobs.start(&body).map_err(unprocessable)?;
        Ok(Json(json!({"id": id})))
    })
    .await
}

async fn job_update(State(app): S, Path(id): Path<i64>, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || match app.jobs.update(id, &body).map_err(unprocessable)? {
        true => Ok(Json(json!({"ok": true}))),
        false => Err(not_found(format!("no job {id}"))),
    })
    .await
}

#[derive(serde::Deserialize)]
pub(crate) struct JobsQuery {
    #[serde(default = "fifty")]
    limit: usize,
}

fn fifty() -> usize {
    50
}

/// Running jobs and the newest ended ones.
pub(crate) async fn jobs_list(
    State(app): S,
    axum::extract::Query(q): axum::extract::Query<JobsQuery>,
) -> Answer<Value> {
    blocking(move || Ok(Json(app.jobs.list(q.limit.clamp(1, 500))?))).await
}

/// How fresh each namespace is (from kurag-sync's file reports).
pub(crate) async fn freshness(State(app): S) -> Answer<Value> {
    blocking(move || Ok(Json(app.sources.freshness()?))).await
}

/// A root added on the screen: `{"path", "wall"}`.
pub(crate) async fn root_add(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        app.sources.add_root(&body).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// Removes a root added on the screen: `{"path"}`.
pub(crate) async fn root_remove(State(app): S, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        let path = body["path"].as_str().unwrap_or("");
        app.sources.remove_root(path).map_err(unprocessable)?;
        Ok(Json(sources_full(&app)?))
    })
    .await
}

/// kurag-sync's report of one source's files after a run.
async fn source_files_report(State(app): S, Path(name): Path<String>, Json(body): Json<Value>) -> Answer<Value> {
    blocking(move || {
        let n = app.sources.set_files(&name, &body).map_err(unprocessable)?;
        Ok(Json(json!({"files": n})))
    })
    .await
}

#[derive(serde::Deserialize)]
pub(crate) struct FilesQuery {
    status: Option<String>,
    q: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "hundred")]
    limit: usize,
}

fn hundred() -> usize {
    100
}

/// One source's files as last reported: failed and empty first.
pub(crate) async fn source_files(
    State(app): S,
    Path(name): Path<String>,
    axum::extract::Query(p): axum::extract::Query<FilesQuery>,
) -> Answer<Value> {
    blocking(move || {
        let status = p.status.filter(|s| !s.is_empty());
        let q = p.q.filter(|s| !s.is_empty());
        Ok(Json(app.sources.files(
            &name,
            status.as_deref(),
            q.as_deref(),
            p.offset,
            p.limit.clamp(1, 1000),
        )?))
    })
    .await
}

fn unprocessable(m: String) -> ApiError {
    ApiError::Status(StatusCode::UNPROCESSABLE_ENTITY, m)
}

async fn health(State(app): S) -> Json<Value> {
    Json(json!({"ok": true, "namespaces": app.store.names()}))
}

/// {namespace: chunks}
pub(crate) fn namespace_counts(app: &App) -> Result<Map<String, Value>, ApiError> {
    let mut out = Map::new();
    for name in app.store.names() {
        if let Some(ns) = app.store.get(&name, false)? {
            out.insert(name, json!(ns.lock().count()?));
        }
    }
    Ok(out)
}

async fn namespaces(State(app): S) -> Answer<Map<String, Value>> {
    blocking(move || namespace_counts(&app).map(Json)).await
}

async fn upsert(State(app): S, Json(req): Json<Upsert>) -> Answer<Value> {
    Store::check(&req.namespace)?;
    let name = req.namespace.clone();
    if req.documents.is_empty() {
        let app = app.clone();
        return blocking(move || {
            let count = match app.store.get(&name, false)? {
                Some(ns) => ns.lock().count()?,
                None => 0,
            };
            Ok(Json(json!({"namespace": name, "count": count})))
        })
        .await;
    }
    // chunks sent again with the same text keep their vectors: only new or changed text is embedded
    let docs = Arc::new(req.documents);
    let known = {
        let (app, docs, name) = (app.clone(), docs.clone(), name.clone());
        blocking(move || match app.store.get(&name, false)? {
            Some(ns) => Ok(ns.lock().unchanged(&docs)?),
            None => Ok(Default::default()),
        })
        .await?
    };
    let texts: Vec<String> = docs
        .iter()
        .filter(|d| !known.contains_key(&d.id))
        .map(|d| d.text.clone())
        .collect();
    let mut fresh = app
        .embed
        .embed(&texts)
        .await
        .map_err(|e| ApiError::Status(StatusCode::BAD_GATEWAY, e))?
        .into_iter();
    let vectors: Vec<Vec<f32>> = docs
        .iter()
        .map(|d| {
            known
                .get(&d.id)
                .cloned()
                .unwrap_or_else(|| fresh.next().unwrap_or_default())
        })
        .collect();
    blocking(move || {
        let ns = app.store.get(&name, true)?.expect("created");
        let count = ns
            .lock()
            .upsert(&docs, &vectors, app.cfg.edge_neighbours, app.cfg.edge_min)?;
        Ok(Json(json!({"namespace": name, "count": count})))
    })
    .await
}

async fn delete(State(app): S, Json(req): Json<Delete>) -> Answer<Value> {
    blocking(move || {
        let prefixes = req.all_prefixes();
        let name = req.namespace;
        let ns = app.store.get(&name, false)?;
        let (Some(ns), false) = (ns, prefixes.is_empty()) else {
            return Ok(Json(json!({"namespace": name, "deleted": 0})));
        };
        let (deleted, empty) = {
            let mut inner = ns.lock();
            let n = inner.delete(&prefixes)?;
            (n, inner.empty()?)
        };
        if empty {
            // nothing left (e.g. its documents moved to another namespace): drop the namespace itself
            drop(ns);
            app.store.drop_namespace(&name)?;
            return Ok(Json(json!({"namespace": name, "deleted": deleted, "removed": true})));
        }
        Ok(Json(json!({"namespace": name, "deleted": deleted})))
    })
    .await
}

/// The namespaces to search that hold chunks.
fn spaces(
    app: &App,
    asked: Option<&[String]>,
    exclude: Option<&[String]>,
    with_chunks: bool,
) -> Result<Vec<Arc<Namespace>>, ApiError> {
    let mut out = Vec::new();
    for name in app.store.expand(asked, exclude) {
        if let Some(ns) = app.store.get(&name, false)?
            && (!with_chunks || ns.lock().count()? > 0)
        {
            out.push(ns);
        }
    }
    Ok(out)
}

async fn search_route(State(app): S, Json(req): Json<Search>) -> Answer<Vec<Hit>> {
    let req = Arc::new(checked(req)?);
    let found = {
        let (app, req) = (app.clone(), req.clone());
        blocking(move || spaces(&app, req.namespaces.as_deref(), req.exclude.as_deref(), true)).await?
    };
    if found.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let q = if req.mode == Mode::Text {
        None
    } else {
        let mut v = app
            .embed
            .embed(std::slice::from_ref(&req.query))
            .await
            .map_err(|e| ApiError::Status(StatusCode::BAD_GATEWAY, e))?;
        v.pop()
    };
    blocking(move || {
        let hits = search::run(&found, &req, q.as_deref())?;
        if req.count {
            app.usage
                .count(hits.iter().map(|h| (h.namespace.as_str(), h.id.as_str())), now());
        }
        Ok(Json(hits))
    })
    .await
}

/// The search page's search: the same, never counted as a use of the files found (`/unused`).
pub(crate) async fn search_ui(state: S, Json(mut req): Json<Search>) -> Answer<Vec<Hit>> {
    req.count = false;
    search_route(state, Json(req)).await
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

#[derive(serde::Deserialize)]
pub struct UnusedQuery {
    /// only this namespace (else all)
    #[serde(default)]
    namespace: Option<String>,
    /// only this source's files
    #[serde(default)]
    source: Option<String>,
    /// not returned for this many days (0: since counting began)
    #[serde(default)]
    days: f64,
    /// at most this many files listed per namespace and source (all are counted)
    #[serde(default = "hundred")]
    limit: usize,
}

/// The files searches have not returned for `days` days, or since counting began (usage.rs): per namespace and
/// source, how many files it has, how many were not returned and those files, never returned first.
pub async fn unused(State(app): S, Query(p): Query<UnusedQuery>) -> Answer<Value> {
    blocking(move || {
        app.usage.flush(&app.store);
        let names = match &p.namespace {
            Some(n) => vec![n.clone()],
            None => app.store.names(),
        };
        // no days: never returned since counting began (no last time is before minus infinity)
        let cutoff = if p.days > 0.0 {
            now() - p.days * 86400.0
        } else {
            f64::NEG_INFINITY
        };
        let mut out = Vec::new();
        for name in names {
            let Some(ns) = app.store.get(&name, false)? else {
                continue;
            };
            let inner = ns.lock();
            let since = crate::usage::since(&inner.db)?;
            for (source, files, unused) in crate::usage::unused(&inner.db, cutoff, p.source.as_deref())? {
                let listed: Vec<Value> = unused
                    .iter()
                    .take(p.limit)
                    .map(|(f, n, last)| json!({"file": f, "hits": n, "last": last}))
                    .collect();
                out.push(
                    json!({"namespace": name, "source": source, "since": since, "files": files,
                    "unused": unused.len(), "list": listed}),
                );
            }
        }
        Ok(Json(
            json!({"cutoff": if cutoff.is_finite() { json!(cutoff) } else { json!(null) }, "namespaces": out}),
        ))
    })
    .await
}

async fn kg_upsert(State(app): S, Json(req): Json<KgUpsert>) -> Answer<Value> {
    blocking(move || {
        let ns = app.store.get(&req.namespace, true)?.expect("created");
        let c = ns.lock().kg_upsert(&req)?;
        Ok(Json(
            json!({"namespace": req.namespace, "entities": c.entities, "relations": c.relations,
                       "mentions": c.mentions, "done": c.done}),
        ))
    })
    .await
}

async fn kg_todo(State(app): S, Json(req): Json<KgTodo>) -> Answer<Value> {
    let req = checked(req)?;
    blocking(move || {
        let ns = app
            .store
            .get(&req.namespace, false)?
            .ok_or_else(|| not_found(format!("no namespace {}", req.namespace)))?;
        let (chunks, remaining) = kg::todo(&ns.lock().db, req.limit)?;
        Ok(Json(
            json!({"namespace": req.namespace, "chunks": chunks, "remaining": remaining}),
        ))
    })
    .await
}

/// A namespace's chunks page by page, in the order they were stored (e.g. to take a shelf's text as a corpus)
async fn chunks(State(app): S, Json(req): Json<Chunks>) -> Answer<Value> {
    let req = checked(req)?;
    blocking(move || {
        let ns = app
            .store
            .get(&req.namespace, false)?
            .ok_or_else(|| not_found(format!("no namespace {}", req.namespace)))?;
        let (chunks, total) = kg::page(&ns.lock().db, req.after, req.limit)?;
        let next = chunks.last().and_then(|c| c["vid"].as_i64());
        Ok(Json(
            json!({"namespace": req.namespace, "chunks": chunks, "next": next, "total": total}),
        ))
    })
    .await
}

async fn kg_delete(State(app): S, Json(req): Json<Delete>) -> Answer<Value> {
    blocking(move || {
        let prefixes = req.all_prefixes();
        let ns = app.store.get(&req.namespace, false)?;
        let (Some(ns), false) = (ns, prefixes.is_empty()) else {
            return Ok(Json(
                json!({"namespace": req.namespace, "relations": 0, "mentions": 0, "entities": 0}),
            ));
        };
        let ranges: Vec<_> = prefixes.iter().map(|p| ids::prefix_range(p)).collect();
        let (relations, mentions, entities) = ns.lock().kg_delete(&ranges)?;
        Ok(Json(
            json!({"namespace": req.namespace, "relations": relations, "mentions": mentions, "entities": entities}),
        ))
    })
    .await
}

async fn kg_search(State(app): S, Json(req): Json<KgSearch>) -> Answer<Value> {
    let req = checked(req)?;
    blocking(move || {
        let (mut entities, mut relations) = (Vec::new(), Vec::new());
        for ns in spaces(&app, req.namespaces.as_deref(), req.exclude.as_deref(), false)? {
            let mut inner = ns.lock();
            let found = kg::find(&inner.db, &req.query, req.limit)?;
            if found.is_empty() {
                continue;
            }
            let around = inner.kg_around(&found, req.depth, req.limit * 5)?;
            entities.extend(
                around
                    .entities
                    .into_iter()
                    .map(|(name, kind, description, chunks)| KgEntity {
                        namespace: ns.name.clone(),
                        name,
                        kind,
                        description,
                        chunks,
                    }),
            );
            relations.extend(around.relations.into_iter().map(
                |(source, target, kind, description, weight, chunks)| KgRelation {
                    namespace: ns.name.clone(),
                    source,
                    target,
                    kind,
                    description,
                    weight,
                    chunks,
                },
            ));
        }
        Ok(Json(json!({"entities": entities, "relations": relations})))
    })
    .await
}

async fn rebuild(State(app): S, Json(req): Json<Rebuild>) -> Answer<Map<String, Value>> {
    blocking(move || {
        let names = match req.namespace {
            Some(n) => vec![n],
            None => app.store.names(),
        };
        let mut out = Map::new();
        for name in names {
            let ns = app
                .store
                .get(&name, false)?
                .ok_or_else(|| not_found(format!("no namespace {name}")))?;
            let n = ns.lock().rebuild()?;
            out.insert(name, json!(n));
        }
        Ok(Json(out))
    })
    .await
}
