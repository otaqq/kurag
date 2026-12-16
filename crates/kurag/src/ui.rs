//! The browser view (`ui/`, built into the binary with the feature "ui"): a frame with a side menu (`app.mjs`) and
//! its pages. The graph page (`graph.mjs`) draws the sections of a namespace and the similarity links between them,
//! around one section at a time, each labelled with its keywords (`sections.rs`); its JSON routes are those of
//! txtai-kura's graph view. Served under `/ui` behind a Basic login (`UI_USER`, `UI_PASSWORD`); there is no `/ui`
//! without a password.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use base64::Engine;
use kurag_core::ids;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::{ApiError, App, blocking, namespace_counts, same};
use crate::kg;
use crate::sections;
use crate::store::Namespace;

type S = State<Arc<App>>;

const INDEX: &str = include_str!("../../../ui/index.html");
const APP: &str = include_str!("../../../ui/app.mjs");
const GRAPH: &str = include_str!("../../../ui/graph.mjs");
const STYLE: &str = include_str!("../../../ui/style.css");
const ICON: &str = include_str!("../../../ui/icon.svg");
const CYTOSCAPE: &str = include_str!("../../../ui/vendor/cytoscape.min.js");
const PREACT: &str = include_str!("../../../ui/vendor/preact.mjs");
const PREACT_HOOKS: &str = include_str!("../../../ui/vendor/preact-hooks.mjs");
const HTM: &str = include_str!("../../../ui/vendor/htm.mjs");
const JS: &str = "text/javascript; charset=utf-8";

/// The `/ui` routes, None when no password is set.
pub fn router(app: Arc<App>) -> Option<Router<Arc<App>>> {
    app.cfg.ui_password.as_ref()?;
    Some(
        Router::new()
            .route("/ui", get(|| file(INDEX, "text/html; charset=utf-8")))
            .route("/ui/app.mjs", get(|| file(APP, JS)))
            .route("/ui/graph.mjs", get(|| file(GRAPH, JS)))
            .route("/ui/style.css", get(|| file(STYLE, "text/css; charset=utf-8")))
            .route("/ui/icon.svg", get(|| file(ICON, "image/svg+xml")))
            .route("/ui/vendor/cytoscape.min.js", get(|| file(CYTOSCAPE, JS)))
            .route("/ui/vendor/preact.mjs", get(|| file(PREACT, JS)))
            .route("/ui/vendor/preact-hooks.mjs", get(|| file(PREACT_HOOKS, JS)))
            .route("/ui/vendor/htm.mjs", get(|| file(HTM, JS)))
            .route("/ui/namespaces", get(namespaces))
            .route("/ui/search", axum::routing::post(crate::http::search_ui))
            .route("/ui/search/{namespace}", get(search))
            .route("/ui/hubs/{namespace}", get(hubs))
            .route("/ui/around/{namespace}", get(around))
            .route("/ui/section/{namespace}", get(section))
            .route("/ui/kg/entities/{namespace}", get(kg_entities))
            .route("/ui/kg/around/{namespace}", get(kg_around))
            .route("/ui/sources", get(crate::http::sources_view))
            .route(
                "/ui/sources/{name}",
                put(crate::http::source_override).delete(crate::http::source_reset),
            )
            .route("/ui/sources/{name}/files", get(crate::http::source_files))
            .route(
                "/ui/sources/{name}/toml",
                get(crate::http::source_toml).put(crate::http::source_toml_set),
            )
            .route(
                "/ui/sources/{name}/run",
                axum::routing::post(crate::http::source_run_ui),
            )
            .route(
                "/ui/roots",
                axum::routing::post(crate::http::root_add).delete(crate::http::root_remove),
            )
            .route("/ui/asks", axum::routing::post(crate::http::ask_ui))
            .route("/ui/asks/{id}", get(crate::http::asked_ui))
            .route("/ui/jobs", get(crate::http::jobs_list))
            .route("/ui/schedule", get(crate::http::schedule_view))
            .route("/ui/extract/run", axum::routing::post(crate::http::extract_run_ui))
            .route("/ui/unused", get(crate::http::unused))
            .route("/ui/settings", get(settings))
            .route("/ui/machines", get(machines))
            .route("/ui/machines/leases/{id}", axum::routing::delete(release))
            .route("/ui/machines/{name}/off", axum::routing::post(turn_off))
            .route("/ui/machines/{name}/on", axum::routing::post(turn_on))
            .route("/ui/freshness", get(crate::http::freshness))
            .route_layer(middleware::from_fn_with_state(app, login)),
    )
}

async fn file(body: &'static str, kind: &'static str) -> Response {
    ([(header::CONTENT_TYPE, kind)], body).into_response()
}

async fn login(State(app): S, req: Request, next: Next) -> Response {
    let password = app.cfg.ui_password.as_deref().unwrap_or_default();
    let want = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{}:{password}", app.cfg.ui_user))
    );
    let got = req
        .headers()
        .get(header::AUTHORIZATION)
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    if password.is_empty() || !same(got, want.as_bytes()) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Basic realm=\"kurag\"")],
            "login required",
        )
            .into_response();
    }
    next.run(req).await
}

/// The settings this server runs with, secrets left out (settings.rs).
async fn settings(State(app): S) -> Result<Json<Value>, ApiError> {
    blocking(move || {
        // without a readable sources table the leases are unknown; the rest still shows
        let reported = app.sources.tasukeai().unwrap_or_default();
        let t = crate::machines::Tasukeai::from(&app.cfg, &reported);
        let named = t
            .as_ref()
            .is_some_and(|t| reported.iter().any(|r| r.0.trim_end_matches('/') == t.url));
        let used = t.as_ref().map(|t| (t.url.as_str(), t.jobs.as_slice()));
        let groups = crate::settings::view(&app.cfg, used, named);
        Ok(Json(json!({"version": env!("CARGO_PKG_VERSION"), "groups": groups})))
    })
    .await
}

fn open(app: &App, name: &str) -> Result<Arc<Namespace>, ApiError> {
    app.store
        .get(name, false)?
        .ok_or_else(|| ApiError::Status(StatusCode::NOT_FOUND, format!("no namespace {name}")))
}

/// A section as the view shows it: its keywords as label (else its heading or page), its file, its heading or page.
fn describe(db: &Connection, section: &str) -> Result<Value, ApiError> {
    let (source, rest) = section.split_once(':').unwrap_or(("", section));
    let (file, name) = rest.split_once('#').unwrap_or((rest, ""));
    let (keywords, from) = sections::label(db, section)?;
    let label = if !keywords.is_empty() {
        keywords
    } else if !name.is_empty() {
        name.to_string()
    } else {
        file.to_string()
    };
    // a web page's chunks name its URL as their source (kurag-sync, #22): the view links to the page
    let url: Option<String> = db
        .query_row(
            "select source from chunks where id >= ?1 and id < ?2 and source like 'http%' limit 1",
            (format!("{section}#"), format!("{section}$")),
            |r| r.get(0),
        )
        .ok();
    Ok(
        json!({"id": section, "label": label, "keywords_from": from, "name": name, "file": format!("{source}:{file}"),
        "url": url}),
    )
}

async fn namespaces(State(app): S) -> Result<Json<serde_json::Map<String, Value>>, ApiError> {
    blocking(move || namespace_counts(&app).map(Json)).await
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    #[serde(default = "twenty")]
    limit: usize,
}

fn twenty() -> usize {
    20
}

/// The sections of the namespace whose chunks are closest to the text q, best first.
async fn search(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<SearchQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let limit = p.limit.clamp(1, 100);
    let ns = {
        let (app, name) = (app.clone(), name.clone());
        blocking(move || open(&app, &name)).await?
    };
    let q = app
        .embed
        .embed(std::slice::from_ref(&p.q))
        .await
        .map_err(|e| ApiError::Status(StatusCode::BAD_GATEWAY, e))?
        .pop()
        .unwrap_or_default();
    blocking(move || {
        let inner = ns.lock();
        let hits = inner.vector_search(&q, limit * 3)?;
        let rows = inner.chunks(&hits.iter().map(|h| h.0).collect::<Vec<_>>())?;
        // by score: the first chunk of a section is its best
        let mut best: Vec<(String, f64)> = Vec::new();
        for (vid, score) in hits {
            if let Some((id, _, _)) = rows.get(&vid) {
                let sec = ids::section_of(id);
                if !best.iter().any(|(s, _)| s == sec) {
                    best.push((sec.to_string(), score));
                }
            }
        }
        best.truncate(limit);
        let mut out = Vec::new();
        for (sec, score) in best {
            let mut d = describe(&inner.db, &sec)?;
            d["score"] = json!((score * 1000.0).round() / 1000.0);
            out.push(d);
        }
        Ok(Json(out))
    })
    .await
}

#[derive(Deserialize)]
struct HubsQuery {
    #[serde(default = "strong")]
    min_weight: f64,
    #[serde(default = "twenty")]
    limit: usize,
}

fn strong() -> f64 {
    0.75
}

/// The sections with the most links at least min_weight similar: places to start without a search.
async fn hubs(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<HubsQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    blocking(move || {
        let ns = open(&app, &name)?;
        let inner = ns.lock();
        let mut out = Vec::new();
        for (sec, n) in sections::hubs(&inner.db, p.min_weight, p.limit.clamp(1, 100))? {
            let mut d = describe(&inner.db, &sec)?;
            d["links"] = json!(n);
            out.push(d);
        }
        Ok(Json(out))
    })
    .await
}

#[derive(Deserialize)]
struct AroundQuery {
    key: String,
    #[serde(default = "one")]
    depth: usize,
    #[serde(default = "strong")]
    min_weight: f64,
    #[serde(default = "sixty")]
    limit: usize,
}

fn one() -> usize {
    1
}

fn sixty() -> usize {
    60
}

/// The section `key` and the sections linked to it at least `min_weight` similar, up to `depth` steps away and
/// `limit` more sections (the strongest links first), with the edges between them. A whole big namespace
/// (thousands of sections) is too many to lay out in a browser and too dense to read.
async fn around(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<AroundQuery>,
) -> Result<Json<Value>, ApiError> {
    let (depth, limit) = (p.depth.clamp(1, 3), p.limit.clamp(1, 300));
    blocking(move || {
        let ns = open(&app, &name)?;
        let inner = ns.lock();
        let db = &inner.db;
        if sections::chunk_counts(db, std::slice::from_ref(&p.key))?.is_empty() {
            return Err(ApiError::Status(StatusCode::NOT_FOUND, format!("no section {}", p.key)));
        }
        // breadth first, the strongest links first; `order` keeps the sections in the order they were reached
        let mut steps: HashMap<String, usize> = HashMap::from([(p.key.clone(), 0)]);
        let mut order = vec![p.key.clone()];
        let mut frontier = vec![p.key.clone()];
        for step in 1..=depth {
            let adj = sections::links(db, &frontier, p.min_weight)?;
            let mut found: HashMap<String, f64> = HashMap::new();
            for s in &frontier {
                for (t, &w) in adj.get(s).into_iter().flatten() {
                    if !steps.contains_key(t) && w > found.get(t).copied().unwrap_or(0.0) {
                        found.insert(t.clone(), w);
                    }
                }
            }
            let mut next: Vec<(String, f64)> = found.into_iter().collect();
            next.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            next.truncate((limit + 1).saturating_sub(steps.len()));
            frontier = next.into_iter().map(|(s, _)| s).collect();
            for s in &frontier {
                steps.insert(s.clone(), step);
                order.push(s.clone());
            }
            if frontier.is_empty() {
                break;
            }
        }
        let adj = sections::links(db, &order, p.min_weight)?;
        let counts = sections::chunk_counts(db, &order)?;
        let mut edges = Vec::new();
        for a in &order {
            for (b, w) in adj.get(a).into_iter().flatten() {
                if a < b && steps.contains_key(b) {
                    edges.push(json!({"source": a, "target": b, "weight": (w * 1000.0).round() / 1000.0}));
                }
            }
        }
        let mut nodes = Vec::new();
        for s in &order {
            let mut d = describe(db, s)?;
            d["chunks"] = json!(counts.get(s).copied().unwrap_or(0));
            d["step"] = json!(steps[s]);
            nodes.push(d);
        }
        Ok(Json(json!({"key": p.key, "nodes": nodes, "edges": edges})))
    })
    .await
}

#[derive(Deserialize)]
struct SectionQuery {
    key: String,
}

/// The text of a section: its chunks in order.
async fn section(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<SectionQuery>,
) -> Result<Json<Value>, ApiError> {
    blocking(move || {
        let ns = open(&app, &name)?;
        let inner = ns.lock();
        let (source, text) = sections::text(&inner.db, &p.key)?.unwrap_or_default();
        Ok(Json(json!({"key": p.key, "source": source, "text": text})))
    })
    .await
}

#[derive(Deserialize)]
struct KgFindQuery {
    #[serde(default)]
    q: String,
    #[serde(default = "twenty")]
    limit: usize,
}

/// Entities of the namespace's knowledge graph matching q (`kg::find`), or with no q the most linked ones; each
/// with its type, description and number of relations (`links`).
async fn kg_entities(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<KgFindQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let limit = p.limit.clamp(1, 100);
    blocking(move || {
        let ns = open(&app, &name)?;
        let inner = ns.lock();
        let db = &inner.db;
        let eids = if p.q.trim().is_empty() {
            kg::hubs(db, limit)?
        } else {
            kg::find(db, &p.q, limit)?
        };
        let mut rows = kg::rows(db, &eids)?;
        // those named like q (case ignored) come first; among them, "Pod" with many relations before "POD" with few
        let q = p.q.trim().to_lowercase();
        rows.sort_by_key(|r| if r.0.to_lowercase() == q { (0, -r.3) } else { (1, 0) });
        let out = rows
            .into_iter()
            .map(|(name, kind, description, links)| {
                json!({"name": name, "type": kind, "description": description, "links": links})
            })
            .collect();
        Ok(Json(out))
    })
    .await
}

#[derive(Deserialize)]
struct KgAroundQuery {
    /// start from this entity (its exact name)
    #[serde(default)]
    entity: String,
    /// or from the entities mentioned in this section
    #[serde(default)]
    section: String,
    /// only what was found in the chunks of this source
    #[serde(default)]
    source: String,
    #[serde(default = "one")]
    depth: usize,
    #[serde(default = "sixty")]
    limit: usize,
}

/// The source of a chunk or section id (`<source>:<file>#...`).
fn source_of(id: &str) -> &str {
    id.split_once(':').map_or("", |(s, _)| s)
}

/// The relations from one entity to another, drawn as one edge.
#[derive(Default)]
struct Pair<'a> {
    types: Vec<&'a str>,
    descriptions: Vec<&'a str>,
    /// the heaviest
    weight: f64,
    chunks: Vec<String>,
}

/// The sections of these chunk ids, each once, in their order.
fn sections_of(chunks: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in chunks {
        let s = ids::section_of(c);
        if !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    }
    out
}

/// The knowledge graph around an entity, or around the entities a section mentions: the entities reached within
/// `depth` steps (at most `limit`), the relations walked, and for each the sections it was found in. Only the
/// neighbourhood is drawn, so a namespace with many entities stays light. The relations from one entity to another
/// are one edge with their types (an LLM often finds several between two common entities: "contains", "controls",
/// ...); the walk takes more relations than `limit` so such pairs do not crowd out the entities. `source` keeps what
/// one source's chunks said (and the start entities); `sources` lists the sources found around, for a filter.
async fn kg_around(
    State(app): S,
    Path(name): Path<String>,
    Query(p): Query<KgAroundQuery>,
) -> Result<Json<Value>, ApiError> {
    let (depth, limit) = (p.depth.clamp(1, 3), p.limit.clamp(1, 300));
    blocking(move || {
        let ns = open(&app, &name)?;
        let mut inner = ns.lock();
        let start = if !p.entity.is_empty() {
            let Some(eid) = kg::named(&inner.db, &p.entity)? else {
                return Err(ApiError::Status(
                    StatusCode::NOT_FOUND,
                    format!("no entity {}", p.entity),
                ));
            };
            vec![eid]
        } else if !p.section.is_empty() {
            let mut eids = kg::mentioned_in(&inner.db, &p.section)?;
            eids.truncate(limit);
            eids
        } else {
            return Err(ApiError::Status(
                StatusCode::BAD_REQUEST,
                "entity or section is needed".into(),
            ));
        };
        let starts: Vec<String> = kg::rows(&inner.db, &start)?.into_iter().map(|r| r.0).collect();
        let mut around = inner.kg_around(&start, depth, limit * 4)?;
        around.entities.truncate(limit.max(start.len()));
        let db = &inner.db;
        let mut sources: Vec<&str> = around
            .entities
            .iter()
            .flat_map(|e| e.3.iter())
            .chain(around.relations.iter().flat_map(|r| r.5.iter()))
            .map(|c| source_of(c))
            .filter(|s| !s.is_empty())
            .collect();
        sources.sort();
        sources.dedup();
        let keep = |chunks: &[String]| p.source.is_empty() || chunks.iter().any(|c| source_of(c) == p.source);
        let only = |chunks: &[String]| -> Vec<String> {
            chunks
                .iter()
                .filter(|c| p.source.is_empty() || source_of(c) == p.source)
                .cloned()
                .collect()
        };
        let drawn: Vec<&str> = around.entities.iter().map(|e| e.0.as_str()).collect();
        // (source, target) -> what was found between them, in the order walked
        let mut pairs: Vec<((&str, &str), Pair)> = Vec::new();
        for (source, target, kind, description, weight, chunks) in &around.relations {
            if !keep(chunks) || !drawn.contains(&source.as_str()) || !drawn.contains(&target.as_str()) {
                continue;
            }
            let key = (source.as_str(), target.as_str());
            let i = match pairs.iter().position(|(k, _)| *k == key) {
                Some(i) => i,
                None => {
                    pairs.push((key, Pair::default()));
                    pairs.len() - 1
                }
            };
            let v = &mut pairs[i].1;
            v.types.push(kind);
            if !description.is_empty() {
                v.descriptions.push(description);
            }
            v.weight = v.weight.max(*weight);
            v.chunks.extend(only(chunks));
        }
        let mut edges = Vec::new();
        let mut touched: Vec<&str> = Vec::new();
        for (
            (source, target),
            Pair {
                types,
                descriptions,
                weight,
                chunks,
            },
        ) in pairs
        {
            touched.extend([source, target]);
            let label = match types.len() {
                0..=2 => types.join(", "),
                n => format!("{}, {}, +{}", types[0], types[1], n - 2),
            };
            edges.push(
                json!({"id": format!("{source}|{target}"), "source": source, "target": target,
                "label": label, "types": types, "descriptions": descriptions, "weight": weight,
                "sections": sections_of(&chunks)}),
            );
        }
        let mut nodes = Vec::new();
        for (name, kind, description, chunks) in &around.entities {
            let first = starts.contains(name);
            if !(first || keep(chunks) || touched.contains(&name.as_str())) {
                continue;
            }
            let links = match kg::named(db, name)? {
                Some(eid) => kg::links(db, eid)?,
                None => 0,
            };
            nodes.push(
                json!({"id": name, "name": name, "type": kind, "description": description, "links": links,
                "start": first, "sections": sections_of(&only(chunks))}),
            );
        }
        Ok(Json(
            json!({"start": starts, "nodes": nodes, "edges": edges, "sources": sources}),
        ))
    })
    .await
}

/// The machines kurag's work can go to and what each is doing (machines.rs); `{"machines": null}` without
/// `TASUKEAI_URL`, `{"error"}` when tasukeai does not answer.
async fn machines(State(app): S) -> Result<Json<Value>, ApiError> {
    let (running, reported) = {
        let app = app.clone();
        blocking(move || {
            Ok((
                app.jobs.list(0)?,
                app.sources
                    .tasukeai()
                    .map_err(|e| ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR, e))?,
            ))
        })
        .await?
    };
    let Some(t) = crate::machines::Tasukeai::from(&app.cfg, &reported) else {
        return Ok(Json(json!({"machines": null})));
    };
    let running = running["running"].as_array().cloned().unwrap_or_default();
    Ok(Json(match t.view(&running).await {
        Ok(v) => v,
        Err(e) => json!({"machines": [], "error": e}),
    }))
}

/// The tasukeai the home page shows; 404 without one.
async fn scheduler(app: &Arc<App>) -> Result<crate::machines::Tasukeai, ApiError> {
    let reported = {
        let app = app.clone();
        blocking(move || {
            app.sources
                .tasukeai()
                .map_err(|e| ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR, e))
        })
        .await?
    };
    crate::machines::Tasukeai::from(&app.cfg, &reported)
        .ok_or_else(|| ApiError::Status(StatusCode::NOT_FOUND, "no tasukeai".into()))
}

/// Give back one of kurag's leases from the home page.
async fn release(State(app): S, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    scheduler(&app)
        .await?
        .release(&id)
        .await
        .map_err(|e| ApiError::Status(StatusCode::CONFLICT, e))?;
    Ok(Json(json!({"released": id})))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct OffBody {
    #[serde(default)]
    note: String,
}

/// Turn a machine off for kurag's jobs from the home page, as the login's user (machines.rs).
async fn turn_off(
    State(app): S,
    Path(name): Path<String>,
    body: Option<Json<OffBody>>,
) -> Result<Json<Value>, ApiError> {
    let note = body.map(|Json(b)| b.note).unwrap_or_default();
    let t = scheduler(&app).await?;
    let v = t.turn_off(&name, &app.cfg.ui_user, &note).await;
    v.map(Json).map_err(|e| ApiError::Status(StatusCode::BAD_GATEWAY, e))
}

async fn turn_on(State(app): S, Path(name): Path<String>) -> Result<Json<Value>, ApiError> {
    let v = scheduler(&app).await?.turn_on(&name).await;
    v.map(Json).map_err(|e| ApiError::Status(StatusCode::BAD_GATEWAY, e))
}
