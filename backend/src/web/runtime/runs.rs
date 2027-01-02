//! Standalone `/api/chat` and `/api/chat/:chatId/(run|stream|stop)` handlers.
use super::http_util::{
    json_ok, map_run_error, no_content, query_params, read_json_body, require_json_mutation,
    CHAT_BODY_LIMIT,
};
use super::hub::{ProjectContext, RuntimeHub};
use super::models_api::resolve_chat_selection;
use super::sse::{generate_chat_id, read_history, sse_response, valid_ui_message};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::run_manager::RunInput;
use codeberg_d::session_store::is_valid_session_id;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) async fn handle_chat_submit(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "chats") {
        return response;
    }

    let body = match read_json_body(request, CHAT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let chat_id = match body.get("id") {
        None | Some(Value::Null) => generate_chat_id(),
        Some(Value::String(id)) if is_valid_session_id(id) => id.clone(),
        Some(_) => return text(StatusCode::BAD_REQUEST, "invalid chat id"),
    };

    let messages = body
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let history = match read_history(body.get("history")) {
        Ok(value) => value,
        Err(()) => {
            return text(
                StatusCode::BAD_REQUEST,
                "expected UI messages with ids, roles, and parts",
            );
        }
    };

    let empty_input = messages.is_empty() && history.as_ref().is_none_or(Vec::is_empty);

    if empty_input || messages.iter().any(|msg| !valid_ui_message(msg)) {
        return text(
            StatusCode::BAD_REQUEST,
            "expected UI messages with ids, roles, and parts",
        );
    }

    let request_id = body
        .get("requestId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            messages
                .last()
                .and_then(|msg| msg.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| history.as_ref().and_then(|ids| ids.last().cloned()))
        .unwrap_or_default();

    let trigger = body
        .get("trigger")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let selection = match resolve_chat_selection(hub, body.get("model")).await {
        Ok(selection) => selection,
        Err((status, message)) => return text(status, &message),
    };

    let supported_inputs = selection_inputs(selection.as_ref());

    if let Err(error_message) =
        super::bridges::native_exec::attachments::validate_chat_files(&messages, &supported_inputs)
    {
        return text(StatusCode::BAD_REQUEST, &error_message);
    }

    let input = RunInput {
        chat_id,
        request_id,
        messages,
        history,
        selection,
        trigger,
    };

    let run = match ctx.runs.admit(input).await {
        Ok(run) => run,
        Err(err) => return map_run_error(err),
    };

    let stream = match ctx.runs.stream(&run, 0) {
        Ok(stream) => stream,
        Err(err) => return map_run_error(err),
    };

    sse_response(&run, stream)
}

pub(crate) async fn handle_chat_run_route(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let Some((chat_id, action)) = split_chat_action(&path) else {
        return text(StatusCode::NOT_FOUND, "not found");
    };

    if action == "stop" {
        return handle_chat_stop(ctx, request, chat_id).await;
    }

    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let run = if let Some(request_id) = params.get("requestId") {
        ctx.runs.find_request(chat_id, request_id).await
    } else {
        ctx.runs
            .find(chat_id, params.get("runId").map(String::as_str))
            .await
    };

    let run = match run {
        Ok(Some(run)) => run,
        Ok(None) => {
            return if action == "stream" {
                no_content()
            } else {
                text(StatusCode::NOT_FOUND, "not found")
            };
        }
        Err(err) => return map_run_error(err),
    };

    if action == "run" {
        let record = run.record();
        let events = run.events();
        let message_id = events
            .iter()
            .find(|event| event.get("type").and_then(Value::as_str) == Some("start"))
            .and_then(|event| event.get("messageId"))
            .and_then(Value::as_str);

        let mut payload = json!({
            "id": record.id,
            "requestId": record.request_id,
            "status": record.status,
            "createdAt": record.created_at,
            "finishedAt": record.finished_at,
            "error": record.error,
            "messageId": message_id,
            "eventCount": events.len(),
        });

        if params.get("tools").map(String::as_str) != Some("0") {
            payload["tools"] = Value::Array(run.tools());
        }

        return json_ok(payload);
    }

    let after = match params.get("after") {
        None => 0usize,
        Some(raw) => match raw.parse::<usize>() {
            Ok(cursor) => cursor,
            Err(_) => return text(StatusCode::BAD_REQUEST, "invalid stream cursor"),
        },
    };

    let stream = match ctx.runs.stream(&run, after) {
        Ok(stream) => stream,
        Err(err) => return map_run_error(err),
    };

    sse_response(&run, stream)
}

async fn handle_chat_stop(ctx: &Arc<ProjectContext>, request: Request, chat_id: &str) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "search stops") {
        return response;
    }

    let body = match read_json_body(request, 8192).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let run_id = body.get("runId").and_then(Value::as_str);
    let request_id = body.get("requestId").and_then(Value::as_str);
    let Some((id, by_request)) = run_id
        .map(|val| (val, false))
        .or_else(|| request_id.map(|val| (val, true)))
    else {
        return text(StatusCode::BAD_REQUEST, "runId or requestId required");
    };

    match ctx.runs.stop(chat_id, id, by_request).await {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(err) => map_run_error(err),
    }
}

fn split_chat_action(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/api/chat/")?;
    let (chat_id, action) = rest.split_once('/')?;

    if !is_valid_session_id(chat_id) || !matches!(action, "stream" | "stop" | "run") {
        return None;
    }

    Some((chat_id, action))
}

fn selection_inputs(selection: Option<&Value>) -> Vec<&str> {
    selection
        .and_then(|sel| sel.get("inputs"))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .filter(|items: &Vec<&str>| !items.is_empty())
        .unwrap_or_else(|| vec!["text"])
}
