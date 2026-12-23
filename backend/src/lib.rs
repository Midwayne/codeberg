mod pull;
mod resources;
pub use resources::monitor;
mod cache;
mod projects;
pub use projects::{catalog, startup};
mod worker;
pub use worker::WorkerConfig;

/// Stop model subprocesses before the runtime exits, even during initial indexing.
pub fn shutdown_workers() {
    worker::shutdown_workers()
}

mod files;
mod index;
pub use index::export_chunks;
mod watch;
mod window;

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[derive(Serialize, Clone, serde::Deserialize)]
struct Repo {
    key: String,
    root: PathBuf,
}

struct Backend {
    repos: Vec<Repo>,
    tools: Vec<Value>,
    index: watch::LiveIndex,
    _pull: Option<pull::Schedule>,
}

#[derive(Debug)]
struct Error(u16, &'static str);
type Result<T> = std::result::Result<T, Error>;
const INVALID: Error = Error(400, "INVALID_ARGS");
const MISSING: Error = Error(404, "NOT_FOUND");
const FORBIDDEN: Error = Error(403, "FORBIDDEN");

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => MISSING,
            std::io::ErrorKind::PermissionDenied => FORBIDDEN,
            _ => Error(500, "IO_ERROR"),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap(),
            Json(
                json!({"ok":false,"code":self.1,"message":self.1.to_lowercase().replace('_'," ")}),
            ),
        )
            .into_response()
    }
}

pub fn app(config: &str) -> std::io::Result<Router> {
    with_worker(config, None)
}
pub fn with_worker(config: &str, worker: Option<WorkerConfig>) -> std::io::Result<Router> {
    build_router(config, worker, false)
}
fn build_router(
    config: &str,
    worker: Option<WorkerConfig>,
    background: bool,
) -> std::io::Result<Router> {
    let repos = parse_roots(config)?;
    let mut tools: Vec<Value> = serde_json::from_str(include_str!("tools.json"))?;
    if worker.is_none() {
        tools.retain(|t| !matches!(string(t, "name"), "search" | "hybrid_search"))
    }
    let index = watch::LiveIndex::new(&repos, worker, background)?;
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
        .route("/tools/call", post(call))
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
    Json(
        json!({"status":if s.index.failed(){"error"}else{"ok"},"pid":std::process::id(),"ready":ready&&!repos.is_empty(),"indexing":s.index.indexing(),"index_backend":index::backend_name(),"vectors_enabled":s.index.vectors,"chunks":count,"repos":repos,"version":include_str!("../../VERSION").trim()}),
    )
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
    if q.get("min_score")
        .is_some_and(|v| !v.is_empty() && v.parse::<f32>().is_err())
    {
        return Err(Error(400, "INVALID_MIN_SCORE"));
    }
    let args = json!({
    "query":q["q"],"repo":q.get("repo"),"kind":q.get("kind"),"path_glob":q.get("path_glob"),
    "k":q.get("k").and_then(|v|v.parse::<usize>().ok()).unwrap_or(10),
    "min_score":q.get("min_score").and_then(|v|v.parse::<f32>().ok()).unwrap_or_default()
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

async fn call(State(s): State<Arc<Backend>>, bytes: Bytes) -> Result<Json<Value>> {
    let request: Value = serde_json::from_slice(&bytes).map_err(|_| Error(400, "INVALID_JSON"))?;
    let result = tokio::task::spawn_blocking(move || s.run(&request))
        .await
        .map_err(|_| Error(500, "INTERNAL"))??;
    Ok(Json(json!({"result":result})))
}

fn string<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or_default()
}
fn number(args: &Value, key: &str, default: usize) -> usize {
    args[key]
        .as_u64()
        .filter(|v| *v > 0)
        .map_or(default, |v| v as usize)
}

impl Backend {
    fn run(&self, req: &Value) -> Result<Value> {
        let name = string(req, "name");
        if name.is_empty() {
            return Err(Error(400, "MISSING_NAME"));
        }
        let tool = self
            .tools
            .iter()
            .find(|t| t["name"] == name)
            .ok_or(MISSING)?;
        let empty = json!({});
        let a = req.get("args").unwrap_or(&empty);
        validate(a, &tool["schema"])?;
        if matches!(
            name,
            "search_graph" | "trace_path" | "detect_changes" | "get_architecture"
        ) && !index::graph_enabled()
        {
            return Err(Error(501, "GRAPH_DISABLED"));
        }
        if name == "search" && !self.index.ready() {
            return Err(Error(503, "NOT_READY"));
        }
        if !self.index.parsed()
            && matches!(
                name,
                "find_symbol"
                    | "get_chunk"
                    | "file_outline"
                    | "search_graph"
                    | "trace_path"
                    | "get_architecture"
                    | "detect_changes"
            )
        {
            return Err(Error(503, "NOT_READY"));
        }
        match name {
            "hybrid_search" if !self.index.ready() => {
                self.index.snapshot.read().unwrap().lexical(a, &self.repos)
            }
            "search" | "hybrid_search" => {
                self.index
                    .snapshot
                    .read()
                    .unwrap()
                    .search(a, &self.repos, name == "hybrid_search")
            }
            "repos" => Ok(json!(self.repos)),
            "find_symbol" | "get_chunk" | "file_outline" | "search_graph" => {
                self.index.snapshot.read().unwrap().query(name, a)
            }
            "detect_changes" | "trace_path" | "get_architecture" | "find_references" => self
                .index
                .snapshot
                .read()
                .unwrap()
                .graph(name, a, &self.repos),
            _ => files::run(&self.repos, name, a),
        }
    }
}

fn validate(args: &Value, schema: &Value) -> Result<()> {
    for key in schema["required"].as_array().into_iter().flatten() {
        if args[key.as_str().unwrap()].is_null() {
            return Err(INVALID);
        }
    }
    for (key, v) in args.as_object().ok_or(INVALID)? {
        let valid = match string(&schema["properties"][key], "type") {
            "string" => v.is_string(),
            "integer" => v.is_u64(),
            "number" => v.is_number(),
            "boolean" => v.is_boolean(),
            _ => false,
        };
        if !valid {
            return Err(INVALID);
        }
    }
    Ok(())
}

fn parse_roots(config: &str) -> std::io::Result<Vec<Repo>> {
    let mut repos: Vec<Repo> = vec![];
    for line in config.lines().filter(|s| !s.is_empty()) {
        let (key, path) = line
            .split_once('\t')
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        let root = std::fs::canonicalize(path)?;
        if key.is_empty() || !root.is_dir() || repos.iter().any(|r| r.key == key || r.root == root)
        {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        repos.push(Repo {
            key: key.into(),
            root,
        });
    }

    Ok(repos)
}
