//! Standalone `/api/settings/themes` and lazy `/api/themes/generate` handlers.
use super::bridges::native_exec::run_native_theme;
use super::bridges::record_usage;
use super::config::ExecutionEngine;
use super::http_util::{
    api_error, json_ok, map_local_view_error, read_json_body, require_json_mutation,
    DEFAULT_BODY_LIMIT,
};
use super::hub::RuntimeHub;
use super::models_api::resolve_chat_selection;
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::execution::{TurnEvent, TurnRequest, TurnStatus};
use codeberg_d::local_views::themes::{
    read_theme_state, save_theme_state, validate_generate_request, SavedCustomTheme,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) async fn handle_themes_settings(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    let home = hub.home.clone();

    match *request.method() {
        Method::GET => match tokio::task::spawn_blocking(move || read_theme_state(&home)).await {
            Ok(Ok(state)) => json_ok(state),
            Ok(Err(err)) => map_local_view_error(err),
            Err(_) => api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "themes_unavailable",
                "Could not read themes.",
            ),
        },
        Method::PUT => {
            if let Err(response) = require_json_mutation(&request, Method::PUT, "theme settings") {
                return response;
            }

            let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            let result = tokio::task::spawn_blocking(move || {
                let mut current = read_theme_state(&home)?;
                if let Some(active) = body.get("activeThemeId").and_then(Value::as_str) {
                    current.active_theme_id = active.to_owned();
                }
                if let Some(custom) = body.get("customThemes") {
                    current.custom_themes = serde_json::from_value::<Vec<SavedCustomTheme>>(
                        custom.clone(),
                    )
                    .map_err(|_| {
                        codeberg_d::local_views::LocalViewError::bad_request(
                            "Invalid customThemes payload.",
                        )
                    })?;
                }

                save_theme_state(&home, &current)
            })
            .await;

            match result {
                Ok(Ok(saved)) => json_ok(saved),
                Ok(Err(err)) => map_local_view_error(err),
                Err(_) => api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "themes_unavailable",
                    "Could not save themes.",
                ),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

/// Invokes `ExecutionSupervisor` lazily to generate a theme via the Node worker.
pub(crate) async fn handle_theme_generate(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "theme requests") {
        return response;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let validated = match validate_generate_request(&body) {
        Ok(req) => req,
        Err(err) => return map_local_view_error(err),
    };

    let selection = resolve_chat_selection(hub, None).await;

    if hub.env.execution_engine == ExecutionEngine::Native {
        return match run_native_theme(hub, validated, selection).await {
            Ok(generated) => json_ok(json!({ "theme": generated })),
            Err(message) => text(StatusCode::BAD_GATEWAY, &message),
        };
    }

    if !hub.env.execution_configured {
        return text(
            StatusCode::SERVICE_UNAVAILABLE,
            "Execution worker script is not configured.",
        );
    }

    let mut turn = TurnRequest::task(json!({
        "kind": "theme",
        "prompt": validated.prompt,
        "animated": validated.animated,
        "base": validated.base,
        "selection": selection,
    }));
    turn.daemon_url = Some(hub.daemon_url.clone());
    turn.home = Some(hub.home.to_string_lossy().into_owned());

    let mut handle = match hub.supervisor.start_turn(turn).await {
        Ok(handle) => handle,
        Err(err) => return text(StatusCode::SERVICE_UNAVAILABLE, &err.to_string()),
    };

    let mut theme: Option<Value> = None;
    let usage_dir = hub.home.join("usage");

    while let Some(item) = handle.next().await {
        match item {
            Ok(TurnEvent::Chunk(chunk)) => {
                if chunk.get("type").and_then(Value::as_str) == Some("data-task-result")
                    && chunk.pointer("/data/kind").and_then(Value::as_str) == Some("theme")
                {
                    theme = chunk.pointer("/data/theme").cloned();
                }
            }
            Ok(TurnEvent::Usage(metric)) => {
                record_usage(&usage_dir, metric, &hub.failed_usage_writes);
            }
            Ok(TurnEvent::Tool(_)) => {}
            Ok(TurnEvent::End {
                status: TurnStatus::Failed,
                error,
            }) => {
                let message =
                    error.unwrap_or_else(|| "The chat model could not create a theme.".to_owned());
                return text(StatusCode::BAD_GATEWAY, &message);
            }
            Ok(TurnEvent::End { .. }) => break,
            Err(err) => return text(StatusCode::BAD_GATEWAY, &err.to_string()),
        }
    }

    match theme {
        Some(generated) => json_ok(json!({ "theme": generated })),
        None => text(
            StatusCode::BAD_GATEWAY,
            "The chat model did not finish a theme. Try again or reword the description.",
        ),
    }
}
