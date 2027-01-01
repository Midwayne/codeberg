//! HTTP routes for a single project. The project catalog mounts these routers.

mod arguments;
mod batch;
mod error;
mod expand;
pub mod in_process;
mod resources;
mod spill;
mod tools;

pub(crate) use arguments::{number, string};
pub(crate) use error::{Error, Result, FORBIDDEN, INTERNAL, INVALID, MISSING, NOT_READY};
pub use in_process::InProcessBackend;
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

pub(crate) struct Backend {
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

pub(crate) fn build_backend(
    config: &str,
    worker: Option<WorkerConfig>,
    parsed_path: Option<std::path::PathBuf>,
) -> std::io::Result<Arc<Backend>> {
    let repos = parse_roots(config)?;

    let mut tools: Vec<Value> = serde_json::from_str(include_str!("tools.json"))?;
    if worker.is_none() {
        tools.retain(|tool| !matches!(string(tool, "name"), "search" | "hybrid_search"));
    }

    let background = parsed_path.is_some();
    let index = index::LiveIndex::new(&repos, worker, parsed_path)?;
    let _pull = if background {
        pull::start(&repos)?
    } else {
        None
    };

    Ok(Arc::new(Backend {
        _pull,
        repos,
        tools,
        index,
    }))
}

pub(crate) fn router_from_backend(state: Arc<Backend>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/tools", get(list_tools))
        .route("/tools/batch", post(batch::batch))
        .route("/tools/call", post(tools::call))
        .route("/search", get(search))
        .with_state(state)
}

pub(crate) fn build_router(
    config: &str,
    worker: Option<WorkerConfig>,
    parsed_path: Option<std::path::PathBuf>,
) -> std::io::Result<Router> {
    Ok(router_from_backend(build_backend(
        config,
        worker,
        parsed_path,
    )?))
}

async fn list_tools(State(backend): State<Arc<Backend>>) -> Json<Value> {
    Json(json!({ "tools": backend.tools, "batch": batch::LOOKUPS, "spill":spill::TOOLS }))
}

async fn health(State(backend): State<Arc<Backend>>) -> Json<Value> {
    Json(backend.health_value())
}

impl Backend {
    pub(super) fn health_value(&self) -> Value {
        let snapshot = self.index.snapshot();
        let ready = self.index.ready();
        let mut count = 0;
        let mut repos = Vec::new();

        for repo in &self.repos {
            let chunks = snapshot.count(&repo.key);
            count += chunks;

            repos.push(json!({
                "key": repo.key,
                "ready": ready,
                "chunks": chunks,
            }));
        }

        let mut body = json!({
            "status": if self.index.failed() { "error" } else { "ok" },
            "pid": std::process::id(),
            "ready": ready && !repos.is_empty(),
            "indexing": self.index.indexing(),
            "index_backend": index::backend_name(),
            "vectors_enabled": self.index.vectors,
            "chunks": count,
            "repos": repos,
            "version": include_str!("../../../VERSION").trim()
        });

        if let Some(progress) = self.index.progress() {
            body["progress"] = progress;
        }

        body
    }
}

fn search_arguments(params: &HashMap<String, String>) -> Result<Value> {
    let query = params
        .get("q")
        .filter(|value| !value.is_empty())
        .ok_or(Error::new(400, "MISSING_QUERY", "missing query"))?;

    let k = match params.get("k").map(String::as_str) {
        None | Some("") => 10,
        Some(value) => value
            .parse::<i64>()
            .ok()
            .filter(|&k| k > 0)
            .ok_or(Error::new(400, "INVALID_K", "k must be a positive integer"))?,
    };

    let min_score = match params.get("min_score").map(String::as_str) {
        None | Some("") => 0.0,
        Some(value) => value
            .parse::<f32>()
            .ok()
            .filter(|score| score.is_finite())
            .ok_or(Error::new(
                400,
                "INVALID_MIN_SCORE",
                "min_score must be a finite number",
            ))?,
    };

    Ok(json!({
        "query": query,
        "repo": params.get("repo"),
        "kind": params.get("kind"),
        "path_glob": params.get("path_glob"),
        "k": k,
        "min_score": min_score,
    }))
}

async fn search(
    State(backend): State<Arc<Backend>>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let args = search_arguments(&params)?;

    if !backend.index.ready() {
        return Err(NOT_READY);
    }

    tokio::task::spawn_blocking(move || {
        let index = backend.index.snapshot();
        let hits = index.search(&args, &backend.repos, false)?;
        let mut response = json!({});
        if params.get("expand").is_some_and(|v| v == "1") {
            response["expansions"] = expand::expansions(&index, string(&args, "query"), &hits);
        }
        response["results"] = hits;
        Ok(Json(response))
    })
    .await
    .map_err(|_| INTERNAL)?
}
