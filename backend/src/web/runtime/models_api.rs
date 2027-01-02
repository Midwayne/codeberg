//! Setup status, model settings read, built-in commands, and metadata endpoints.
use super::http_util::{api_error, json_ok, map_local_view_error};
use super::hub::RuntimeHub;
use super::models_write::{put_models, validate_choice};
use super::models_yaml::{load_catalog, CatalogError};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::metadata::{resolve_meta, MetaRequest};
use codeberg_d::settings_file::read;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

pub(crate) async fn handle_setup(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let home = hub.home.clone();
    let env = hub.env.clone();

    let payload = tokio::task::spawn_blocking(move || {
        let saved = match read_saved_choices(&home) {
            Ok(value) => value,
            Err(detail) => {
                return json!({
                    "ready": false,
                    "reason": "invalid-config",
                    "detail": detail,
                    "providers": [],
                });
            }
        };

        match load_catalog(&home, &env) {
            Ok(loaded) => {
                let _ = loaded.catalog.resolve(&saved);
                json!({ "ready": true })
            }
            Err(CatalogError::NoAvailableProviders { missing }) => {
                let detail =
                    "models.yml contains no providers available with the current credentials";
                let reason = if missing.is_empty() {
                    "no-model"
                } else {
                    "missing-credentials"
                };

                json!({
                    "ready": false,
                    "reason": reason,
                    "detail": detail,
                    "providers": missing,
                })
            }
            Err(CatalogError::InvalidConfig(detail)) => json!({
                "ready": false,
                "reason": "invalid-config",
                "detail": detail,
                "providers": [],
            }),
        }
    })
    .await
    .unwrap_or_else(|_| {
        json!({
            "ready": false,
            "reason": "invalid-config",
            "detail": "Setup check failed.",
            "providers": [],
        })
    });

    json_ok(payload)
}

pub(crate) async fn handle_models(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    match *request.method() {
        Method::GET => get_models(hub).await,
        Method::PUT => put_models(hub, request).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(crate) async fn handle_commands(request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    json_ok(builtin_commands())
}

pub(crate) async fn handle_meta(
    hub: &Arc<RuntimeHub>,
    request: Request,
    learning_root: Option<std::path::PathBuf>,
) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let home = hub.home.clone();
    let env = hub.env.clone();

    let result = tokio::task::spawn_blocking(move || {
        let loaded = load_catalog(&home, &env).ok();
        let meta_req = MetaRequest {
            fallback_title: "Codeberg".to_owned(),
            codeberg_home: home,
            learning_root,
            catalog: loaded.as_ref().map(|item| &item.catalog),
        };

        resolve_meta(&meta_req)
    })
    .await;

    match result {
        Ok(Ok(meta)) => json_ok(meta),
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "meta_failed",
            "Could not resolve metadata.",
        ),
    }
}

/// Resolves the model selection passed to native chat or theme execution.
/// Returns `400 Bad Request` when an explicit per-chat `model` is invalid.
pub(crate) async fn resolve_chat_selection(
    hub: &Arc<RuntimeHub>,
    requested_model: Option<&Value>,
) -> Result<Option<Value>, (StatusCode, String)> {
    let home = hub.home.clone();
    let env = hub.env.clone();
    let requested = requested_model.filter(|value| !value.is_null()).cloned();

    tokio::task::spawn_blocking(move || {
        let loaded = match load_catalog(&home, &env) {
            Ok(loaded) => loaded,
            Err(_) if requested.is_none() => return Ok(None),
            Err(CatalogError::NoAvailableProviders { .. }) => {
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "models.yml contains no providers available with the current credentials"
                        .to_owned(),
                ));
            }
            Err(CatalogError::InvalidConfig(msg)) => return Err((StatusCode::BAD_REQUEST, msg)),
        };

        let saved = read_saved_choices(&home).map_err(|msg| (StatusCode::BAD_REQUEST, msg))?;
        let resolved = loaded.catalog.resolve(&saved);

        let chat = match requested.as_ref() {
            Some(value) => validate_choice(value, &loaded.models)?,
            None => resolved["chat"].clone(),
        };

        let Some(key) = chat["key"].as_str() else {
            return Ok(None);
        };
        let Some(entry) = loaded.models.iter().find(|item| item["key"] == key) else {
            return Err((
                StatusCode::BAD_REQUEST,
                "unknown or unavailable model".to_owned(),
            ));
        };

        let decision_model = resolved["decisions"].as_str().and_then(|dk| {
            loaded
                .decision_models
                .iter()
                .find(|d| d["key"] == dk)
                .cloned()
        });

        Ok(Some(json!({
            "key": key,
            "effort": chat["effort"],
            "model": entry["model"],
            "contextWindow": entry["contextWindow"],
            "inputs": entry["inputs"],
            "pricing": entry.get("pricing").cloned().unwrap_or(Value::Null),
            "overrides": entry.get("overrides").cloned().unwrap_or(Value::Null),
            "decisionModel": decision_model,
            "summary": resolved["summary"],
            "subagents": resolved["subagents"],
        })))
    })
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not resolve model selection.".to_owned(),
        )
    })?
}

async fn get_models(hub: &Arc<RuntimeHub>) -> Response {
    let home = hub.home.clone();
    let env = hub.env.clone();

    let result = tokio::task::spawn_blocking(move || {
        let loaded = load_catalog(&home, &env)?;
        let saved = read_saved_choices(&home).map_err(CatalogError::InvalidConfig)?;

        Ok::<Value, CatalogError>(loaded.catalog.resolve(&saved))
    })
    .await;

    match result {
        Ok(Ok(value)) => json_ok(value),
        Ok(Err(CatalogError::NoAvailableProviders { .. })) => text(
            StatusCode::SERVICE_UNAVAILABLE,
            "models.yml contains no providers available with the current credentials",
        ),
        Ok(Err(CatalogError::InvalidConfig(msg))) => text(StatusCode::BAD_REQUEST, &msg),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "models_failed",
            "Could not load model settings.",
        ),
    }
}

pub(crate) fn read_saved_choices(home: &Path) -> Result<Value, String> {
    let bytes = read(&home.join("model-settings.json"))
        .map_err(|err| format!("Cannot read model-settings.json: {err}"))?;

    match bytes {
        None => Ok(Value::Null),
        Some(bytes) => {
            let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| {
                "Invalid model-settings.json. Repair the JSON or restore a backup.".to_owned()
            })?;

            if parsed.is_object() {
                Ok(parsed)
            } else {
                Err("Invalid model-settings.json. Repair the JSON or restore a backup.".to_owned())
            }
        }
    }
}

fn builtin_commands() -> Value {
    json!([
        {
            "trigger": "/enhance",
            "title": "Enhance prompt",
            "summary": "Turn a request into an agent brief",
            "description": "Maps the impacted code and returns a brief for a coding agent, without making the change.",
            "argHint": "<request>"
        },
        {
            "trigger": "/dumb",
            "title": "Plain-language answer",
            "summary": "Answer without code or jargon",
            "description": "Investigates as usual, then answers in plain language for someone who does not read code.",
            "argHint": "<question>"
        },
        {
            "trigger": "/solo",
            "title": "Main agent only",
            "summary": "Thorough answer, no subagents",
            "description": "Answers thoroughly on its own, without subagents or mid-way questions. Data changes still ask first.",
            "argHint": "<request>"
        }
    ])
}
