//! Standalone project catalog CRUD (`GET/POST /api/projects`, `PATCH/DELETE /api/projects/:id`).
use super::http_util::{
    api_error, json_ok, json_status, read_json_body, require_json_mutation, DEFAULT_BODY_LIMIT,
};
use super::hub::RuntimeHub;
use crate::web::text;
use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

pub(crate) use super::project_ops::{
    handle_open_config, handle_pick_directory, handle_project_retry, handle_project_status,
    handle_source,
};

pub(crate) async fn handle_projects_collection(
    hub: &Arc<RuntimeHub>,
    request: Request,
) -> Response {
    match *request.method() {
        Method::GET => match hub.catalog_json().await {
            Some(catalog) => json_ok(catalog),
            None => api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "catalog_unavailable",
                "Project catalog unavailable.",
            ),
        },
        Method::POST => create_project(hub, request).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(crate) async fn handle_project_item(
    hub: &Arc<RuntimeHub>,
    request: Request,
    id: &str,
) -> Response {
    match *request.method() {
        Method::PATCH => rename_project(hub, request, id).await,
        Method::DELETE => {
            if let Err(response) =
                require_json_mutation(&request, Method::DELETE, "project changes")
            {
                return response;
            }

            let body = match read_json_body(request, 8192).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            let mode = body["mode"].as_str().unwrap_or("");
            hub.delete_project(id, mode).await
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn create_project(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "project changes") {
        return response;
    }

    let body = match read_json_body(request, 8192).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let Ok(req) = Request::builder()
        .method("POST")
        .uri("/projects")
        .header("content-type", "application/json")
        .body(Body::from(bytes))
    else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "create_failed",
            "Could not create project.",
        );
    };

    let Ok(resp) = hub.daemon_app.clone().oneshot(req).await;

    let status = resp.status();
    let raw = to_bytes(resp.into_body(), DEFAULT_BODY_LIMIT)
        .await
        .unwrap_or_default();
    let mut parsed: Value = serde_json::from_slice(&raw).unwrap_or_else(|_| json!({}));

    if status == StatusCode::CREATED {
        hub.enrich_project(&mut parsed);
    } else if status == StatusCode::CONFLICT {
        if let Some(project) = parsed.get_mut("project") {
            hub.enrich_project(project);
        }
    }

    json_status(status, parsed)
}

async fn rename_project(hub: &Arc<RuntimeHub>, request: Request, id: &str) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::PATCH, "project changes") {
        return response;
    }

    if hub.resolve_project_id(Some(id)).await.is_none() {
        return text(StatusCode::NOT_FOUND, "project not found");
    }

    let body = match read_json_body(request, 8192).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    if !body.is_object() {
        return json_status(
            StatusCode::BAD_REQUEST,
            json!({ "message": "invalid project name" }),
        );
    }

    let bytes = serde_json::to_vec(&json!({ "name": body["name"] })).unwrap_or_default();
    let Ok(req) = Request::builder()
        .method("PATCH")
        .uri(format!("/projects/{id}"))
        .header("content-type", "application/json")
        .body(Body::from(bytes))
    else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "rename_failed",
            "Could not rename project.",
        );
    };

    let Ok(resp) = hub.daemon_app.clone().oneshot(req).await;

    let status = resp.status();
    let raw = to_bytes(resp.into_body(), DEFAULT_BODY_LIMIT)
        .await
        .unwrap_or_default();
    let mut parsed: Value = serde_json::from_slice(&raw).unwrap_or_else(|_| json!({}));

    if status.is_success() {
        hub.enrich_project(&mut parsed);
    }

    json_status(status, parsed)
}
