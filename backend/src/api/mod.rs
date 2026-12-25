//! HTTP routes for a single project. The project catalog mounts these routers.
mod arguments;
mod error;
mod resources;
mod tools;

pub(crate) use arguments::{number, string};
pub(crate) use error::{Error, Result, FORBIDDEN, INVALID, MISSING};
pub use resources::monitor;

use crate::{
    embeddings::WorkerConfig,
    index,
    workspace::{parse_roots, pull, Repo},
};
use axum::{
    extract::{Query, State},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

struct Backend {
    repos: Vec<Repo>,
    tools: Vec<Value>,
    index: index::LiveIndex,
    _pull: Option<pull::Schedule>,
}

pub fn app(config: &str) -> std::io::Result<Router> {
    with_worker(config, None)
}

pub fn with_worker(config: &str, worker: Option<WorkerConfig>) -> std::io::Result<Router> {
    build_router(config, worker, None)
}

pub(crate) fn build_router(
    config: &str,
    worker: Option<WorkerConfig>,
    parsed_path: Option<std::path::PathBuf>,
) -> std::io::Result<Router> {
    let repos = parse_roots(config)?;
    let mut tools: Vec<Value> = serde_json::from_str(include_str!("tools.json"))?;
    if worker.is_none() {
        tools.retain(|t| !matches!(string(t, "name"), "search" | "hybrid_search"))
    }
    let background = parsed_path.is_some();
    let index = index::LiveIndex::new(&repos, worker, parsed_path)?;
    let _pull = if background {
        pull::start(&repos)?
    } else {
        None
    };
    let state = Arc::new(Backend {
        _pull,
        repos,
        tools,
        index,
    });
    Ok(Router::new()
        .route("/health", get(health))
        .route(
            "/tools",
            get(|State(s): State<Arc<Backend>>| async move { Json(json!({"tools":s.tools})) }),
        )
        .route("/tools/call", post(tools::call))
        .route("/search", get(search))
        .with_state(state))
}

async fn health(State(s): State<Arc<Backend>>) -> Json<Value> {
    let snapshot = s.index.snapshot.read().unwrap().clone();
    let ready = s.index.ready();
    let repos: Vec<_> = s
        .repos
        .iter()
        .map(|r| json!({"key":r.key,"ready":ready,"chunks":snapshot.count(&r.key)}))
        .collect();
    let count: usize = repos
        .iter()
        .map(|r| r["chunks"].as_u64().unwrap() as usize)
        .sum();
    Json(json!({
        "status": if s.index.failed() { "error" } else { "ok" },
        "pid": std::process::id(),
        "ready": ready && !repos.is_empty(),
        "indexing": s.index.indexing(),
        "index_backend": index::backend_name(),
        "vectors_enabled": s.index.vectors,
        "chunks": count,
        "repos": repos,
        "version": include_str!("../../../VERSION").trim()
    }))
}

async fn search(
    State(s): State<Arc<Backend>>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    if q.get("q").is_none_or(String::is_empty) {
        return Err(Error(400, "MISSING_QUERY"));
    }
    if q.get("k")
        .is_some_and(|v| !v.is_empty() && v.parse::<i64>().unwrap_or(0) <= 0)
    {
        return Err(Error(400, "INVALID_K"));
    }
    let min_score = match q.get("min_score").map(String::as_str) {
        None | Some("") => 0.0,
        Some(value) => value
            .parse::<f32>()
            .ok()
            .filter(|score| score.is_finite())
            .ok_or(Error(400, "INVALID_MIN_SCORE"))?,
    };

    let args = json!({
        "query": q["q"],
        "repo": q.get("repo"),
        "kind": q.get("kind"),
        "path_glob": q.get("path_glob"),
        "k": q.get("k").and_then(|v| v.parse::<usize>().ok()).unwrap_or(10),
        "min_score": min_score
    });
    if !s.index.ready() {
        return Err(Error(503, "NOT_READY"));
    }
    let hits = tokio::task::spawn_blocking(move || {
        s.index
            .snapshot
            .read()
            .unwrap()
            .search(&args, &s.repos, false)
    })
    .await
    .map_err(|_| Error(500, "INTERNAL"))??;
    Ok(Json(json!({"results":hits})))
}
