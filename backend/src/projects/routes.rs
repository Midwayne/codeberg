//! Route catalog mutations and lazily initialize a router per project.

use super::{picker, Manager, Project, Runtime};
use crate::api::{build_router, Error, Result, FORBIDDEN, INVALID, MISSING};
use crate::WorkerConfig;
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

type SharedManager = Arc<Mutex<Manager>>;

pub(super) async fn route(
    State(state): State<SharedManager>,
    mut request: Request,
) -> Result<Response> {
    let path = request.uri().path().to_owned();

    if path == "/projects" && request.method() == Method::GET {
        return Ok(Json(state.lock().unwrap().view()).into_response());
    }

    let (id, endpoint) = match path.strip_prefix("/projects/") {
        Some(rest) => rest.split_once('/').unwrap_or((rest, "")),
        None => ("", path.trim_start_matches('/')),
    };

    if path == "/projects" || matches!(endpoint, "" | "retry") {
        return mutate(state, request, path).await;
    }

    let target = {
        let mut manager = state.lock().unwrap();
        let key = if id.is_empty() {
            &manager.data.default_id
        } else {
            id
        };

        if endpoint == "health" && key.is_empty() {
            return Ok(
                Json(json!({ "status": "idle", "ready": true, "chunks": 0 })).into_response(),
            );
        }

        let project = manager.project(key)?.clone();
        if endpoint == "health" && project.roots.iter().any(|repo| !repo.root.is_dir()) {
            manager.active.remove(&project.id);
            return Ok(unavailable());
        }

        manager.target(project)
    };

    let mut url = format!("/{endpoint}");
    if let Some(query) = request.uri().query() {
        url.push('?');
        url.push_str(query);
    }

    *request.uri_mut() = url.parse().map_err(|_| INVALID)?;
    target.forward(request).await
}

fn unavailable() -> Response {
    let body = json!({
        "ready": false,
        "status": "error",
        "message": "Project directory is unavailable",
    });

    (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response()
}

fn validate_origin(request: &Request) -> Result<()> {
    let headers = request.headers();
    let Some(origin) = headers.get("origin") else {
        return Ok(());
    };

    let host = headers
        .get("host")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();

    if host.is_empty()
        || !(origin == format!("http://{host}").as_str()
            || origin == format!("https://{host}").as_str())
    {
        return Err(FORBIDDEN);
    }

    Ok(())
}

async fn mutate(state: SharedManager, request: Request, path: String) -> Result<Response> {
    validate_origin(&request)?;

    let method = request.method().clone();
    let picking = path == "/projects/pick-directory";

    if picking {
        if method != Method::POST {
            return Err(Error(405, "METHOD_NOT_ALLOWED"));
        }

        let content_type = request.headers().get("content-type");
        if !content_type.is_some_and(|value| value.as_bytes().starts_with(b"application/json")) {
            return Err(Error(415, "INVALID_CONTENT_TYPE"));
        }
    }

    let bytes = to_bytes(request.into_body(), 8192)
        .await
        .map_err(|_| INVALID)?;
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| INVALID)?
    };

    if picking {
        return picker::pick(&body).await;
    }

    tokio::task::spawn_blocking(move || state.lock().unwrap().mutate(method, &path, body))
        .await
        .map_err(|_| Error(500, "INTERNAL"))?
}

// Keep the runtime alive through the request so deletion can detect busy projects.
struct Target {
    runtime: Runtime,
    project: Project,
    worker: Option<WorkerConfig>,
    parsed_path: PathBuf,
}

impl Manager {
    fn project(&self, key: &str) -> Result<&Project> {
        self.data
            .projects
            .iter()
            .find(|project| project.id == key)
            .ok_or(MISSING)
    }

    fn target(&mut self, project: Project) -> Target {
        let runtime = self.active.entry(project.id.clone()).or_default().clone();
        let mut worker = self.worker.clone();

        if let Some(config) = &mut worker {
            config.cache = Some(self.project_dir(&project.id).join("rust-index"));
        }

        Target {
            runtime,
            worker,
            parsed_path: self.parsed_path(&project.id),
            project,
        }
    }
}

impl Target {
    async fn forward(self, request: Request) -> Result<Response> {
        let router = self
            .runtime
            .get_or_try_init(|| async move {
                tokio::task::spawn_blocking(move || {
                    let config = self
                        .project
                        .roots
                        .iter()
                        .map(|repo| format!("{}\t{}", repo.key, repo.root.display()))
                        .collect::<Vec<_>>()
                        .join("\n");

                    build_router(&config, self.worker, Some(self.parsed_path))
                })
                .await
                .map_err(io::Error::other)?
            })
            .await?;

        Ok(router.clone().oneshot(request).await.unwrap())
    }
}
