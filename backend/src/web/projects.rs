use super::{commands::Commands, models::CatalogFiles, source, text, JSON_HEADERS};
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::ProjectRegistry;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::time::timeout;

/// Node owns the deletion gate. Delegate status while it is disposing
/// runtimes, so a poll cannot reopen a project during cleanup.
#[derive(Clone, Default)]
pub(super) struct Deletions {
    pending: Arc<AtomicUsize>,
}

impl Deletions {
    pub(super) fn track(&self, request: &Request) -> Option<Deletion> {
        if request.method() != Method::DELETE || !request.uri().path().starts_with("/api/projects/")
        {
            return None;
        }

        self.pending.fetch_add(1, Ordering::AcqRel);
        Some(Deletion(self.clone()))
    }

    fn active(&self) -> bool {
        self.pending.load(Ordering::Acquire) > 0
    }
}

pub(super) struct Deletion(Deletions);

impl Drop for Deletion {
    fn drop(&mut self) {
        self.0.pending.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) async fn route(request: &mut Request, deletions: &Deletions) -> Option<Response> {
    const GENERATION: &str = "x-codeberg-catalog-generation";

    request.headers_mut().remove(GENERATION);
    let registry = request.extensions().get::<ProjectRegistry>()?.clone();
    let generation = registry.generation();
    request.headers_mut().insert(GENERATION, generation.into());

    match (request.method(), request.uri().path()) {
        (&Method::GET, "/api/source") if !deletions.active() => {
            request.extensions().get::<source::SourceReader>()?;
            source::read(request.headers(), request.uri(), registry).await
        }
        (&Method::GET, "/api/projects") => catalog(registry).await,
        (&Method::GET, "/api/setup") => {
            let files = request.extensions().get::<CatalogFiles>()?.clone();
            files.response(true).await
        }
        (&Method::GET, path) if !deletions.active() => {
            let operation = match path {
                "/api/project/status" => ProjectRead::Status,
                "/api/models" => {
                    ProjectRead::Models(request.extensions().get::<CatalogFiles>()?.clone())
                }
                "/api/commands" => {
                    ProjectRead::Commands(request.extensions().get::<Commands>()?.clone())
                }
                _ => return None,
            };

            operation.respond(request.headers(), registry).await
        }
        _ => None,
    }
}

enum ProjectRead {
    Status,
    Models(CatalogFiles),
    Commands(Commands),
}

impl ProjectRead {
    async fn respond(self, headers: &HeaderMap, registry: ProjectRegistry) -> Option<Response> {
        if headers.get_all("x-codeberg-project").iter().count() > 1 {
            return Some(text(StatusCode::BAD_REQUEST, "invalid project selection"));
        }

        let selected = match headers.get("x-codeberg-project") {
            Some(value) => Some(value.to_str().ok()?),
            None => None,
        };

        match self {
            Self::Status => status(registry, selected.map(str::to_owned)).await,
            Self::Models(files) if registry.contains_project(selected) => {
                files.response(false).await
            }
            Self::Commands(commands) if registry.contains_project(selected) => {
                Some(commands.response())
            }
            Self::Models(_) | Self::Commands(_) => None,
        }
    }
}

async fn catalog(registry: ProjectRegistry) -> Option<Response> {
    tokio::task::spawn_blocking(move || {
        let view = registry.browser_catalog()?;
        Some((JSON_HEADERS, Json(view)).into_response())
    })
    .await
    .ok()?
}

async fn status(registry: ProjectRegistry, selected: Option<String>) -> Option<Response> {
    const BUSY: &str = "Project service did not respond in time. Codeberg may be busy indexing. Try again shortly.";

    let health = registry.health(selected.as_deref());
    let response = match timeout(Duration::from_secs(15), health).await {
        Ok(response) => response?,
        Err(_) => return Some(text(StatusCode::GATEWAY_TIMEOUT, BUSY)),
    };

    if response.status().is_success() {
        return Some((JSON_HEADERS, response).into_response());
    }

    let status = if response.status().is_server_error() {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        response.status()
    };

    let body = to_bytes(response.into_body(), 65536).await.ok()?;
    let error = serde_json::from_slice::<Value>(&body).ok()?;
    let message = error["message"]
        .as_str()
        .unwrap_or("Project service unavailable");
    Some(text(status, message))
}
