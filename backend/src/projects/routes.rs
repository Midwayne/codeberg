use super::{picker, Manager};
use crate::api::build_router;
use crate::api::{Error, Result, FORBIDDEN, INVALID, MISSING};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::Uri,
};
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

pub(super) async fn route(
    State(state): State<Arc<Mutex<Manager>>>,
    mut req: Request,
) -> Result<Response> {
    let path = req.uri().path().to_owned();
    if path == "/projects" && req.method() == Method::GET {
        return Ok(Json(state.lock().unwrap().view()).into_response());
    }
    let (id, endpoint) = if let Some(rest) = path.strip_prefix("/projects/") {
        rest.split_once('/').unwrap_or((rest, ""))
    } else {
        ("", path.trim_start_matches('/'))
    };
    if path == "/projects" || endpoint.is_empty() || endpoint == "retry" {
        let host = req
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if let Some(origin) = req.headers().get("origin") {
            if host.is_empty()
                || !(origin == format!("http://{host}").as_str()
                    || origin == format!("https://{host}").as_str())
            {
                return Err(FORBIDDEN);
            }
        }
        let method = req.method().clone();
        let picking = path == "/projects/pick-directory";
        if picking {
            if method != Method::POST {
                return Err(Error(405, "METHOD_NOT_ALLOWED"));
            }
            if !req
                .headers()
                .get("content-type")
                .is_some_and(|v| v.as_bytes().starts_with(b"application/json"))
            {
                return Err(Error(415, "INVALID_CONTENT_TYPE"));
            }
        }
        let bytes = to_bytes(req.into_body(), 8192).await.map_err(|_| INVALID)?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| INVALID)?
        };
        if picking {
            return picker::pick(&body).await;
        }
        return tokio::task::spawn_blocking(move || {
            state.lock().unwrap().mutate(method, &path, body)
        })
        .await
        .map_err(|_| Error(500, "INTERNAL"))?;
    }

    let (runtime, project, worker, parsed_path) = {
        let mut manager = state.lock().unwrap();
        let key = if id.is_empty() {
            manager.data.default_id.as_str()
        } else {
            id
        };
        if key.is_empty() && endpoint == "health" {
            return Ok(Json(json!({"status":"idle","ready":true,"chunks":0})).into_response());
        }
        let project = manager
            .data
            .projects
            .iter()
            .find(|p| p.id == key)
            .ok_or(MISSING)?
            .clone();
        if endpoint == "health" && project.roots.iter().any(|repo| !repo.root.is_dir()) {
            manager.active.remove(&project.id);
            return Ok((StatusCode::SERVICE_UNAVAILABLE,Json(json!({"ready":false,"status":"error","message":"Project directory is unavailable"}))).into_response());
        }
        let runtime = manager
            .active
            .entry(project.id.clone())
            .or_default()
            .clone();
        let worker = manager.worker.clone().map(|mut c| {
            c.cache = Some(
                manager
                    .home
                    .join("projects")
                    .join(&project.id)
                    .join("rust-index"),
            );
            c
        });
        let parsed_path = manager.parsed_path(&project.id);
        (runtime, project, worker, parsed_path)
    };
    let router = runtime
        .get_or_try_init(|| async move {
            tokio::task::spawn_blocking(move || {
                let config = project
                    .roots
                    .iter()
                    .map(|r| format!("{}\t{}", r.key, r.root.display()))
                    .collect::<Vec<_>>()
                    .join("\n");
                build_router(&config, worker, Some(parsed_path))
            })
            .await
            .map_err(io::Error::other)?
        })
        .await?;
    let mut url = format!("/{endpoint}");
    if let Some(q) = req.uri().query() {
        url.push('?');
        url.push_str(q)
    }
    *req.uri_mut() = url.parse::<Uri>().map_err(|_| INVALID)?;
    Ok(router.clone().oneshot(req).await.unwrap())
}
