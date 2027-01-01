//! Tool-call chunk handlers matching AI SDK's `processUIMessageStream`.
use super::reconstruct_approval::{
    handle_approval_request, handle_approval_response, handle_output_denied,
};
use super::reconstruct_tool_parts::{
    current_step_start, find_tool_index, is_tool_part, upsert_tool_part, PartialToolCall,
    ToolUpdate,
};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub(crate) fn handle_tool_chunk(
    kind: &str,
    chunk: &Map<String, Value>,
    parts: &mut Vec<Value>,
    partials: &mut HashMap<String, PartialToolCall>,
) -> Result<bool, ()> {
    match kind {
        "tool-input-start" => handle_tool_start(chunk, parts, partials).map(|()| true),
        "tool-input-delta" => handle_tool_delta(chunk, parts, partials).map(|()| true),
        "tool-input-available" | "tool-input-error" => {
            handle_tool_input(kind, chunk, parts).map(|()| true)
        }
        "tool-output-available" | "tool-output-error" => {
            handle_tool_output(kind, chunk, parts).map(|()| true)
        }
        "tool-approval-request" => handle_approval_request(chunk, parts).map(|()| true),
        "tool-approval-response" => handle_approval_response(chunk, parts).map(|()| true),
        "tool-output-denied" => handle_output_denied(chunk, parts).map(|()| true),
        _ => Ok(false),
    }
}

fn handle_tool_start(
    chunk: &Map<String, Value>,
    parts: &mut Vec<Value>,
    partials: &mut HashMap<String, PartialToolCall>,
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let name = req_str(chunk, "toolName")?;
    let dynamic = opt_bool(chunk, "dynamic").unwrap_or(false);
    let encoding = opt_str(chunk, "inputEncoding");
    let title = opt_str(chunk, "title");
    let tool_meta = opt_val(chunk, "toolMetadata");

    partials.insert(
        id.clone(),
        PartialToolCall {
            text: String::new(),
            input_encoding: encoding.clone(),
            tool_name: name.clone(),
            dynamic,
            title: title.clone(),
            tool_metadata: tool_meta.clone(),
        },
    );

    upsert_tool_part(
        parts,
        ToolUpdate {
            tool_call_id: id,
            tool_name: name,
            dynamic,
            state: "input-streaming",
            input: None,
            input_encoding: encoding,
            output: None,
            raw_input: None,
            error_text: None,
            preliminary: None,
            provider_executed: opt_bool(chunk, "providerExecuted"),
            title,
            tool_metadata: tool_meta,
            provider_metadata: opt_val(chunk, "providerMetadata"),
        },
        None,
    );

    Ok(())
}

fn handle_tool_delta(
    chunk: &Map<String, Value>,
    parts: &mut Vec<Value>,
    partials: &mut HashMap<String, PartialToolCall>,
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let delta = opt_str(chunk, "inputTextDelta").unwrap_or_default();
    let partial = partials.get_mut(&id).ok_or(())?;
    partial.text.push_str(&delta);

    let parsed_input = if partial.input_encoding.as_deref() == Some("text") {
        Some(Value::String(partial.text.clone()))
    } else {
        serde_json::from_str::<Value>(&partial.text).ok()
    };

    upsert_tool_part(
        parts,
        ToolUpdate {
            tool_call_id: id,
            tool_name: partial.tool_name.clone(),
            dynamic: partial.dynamic,
            state: "input-streaming",
            input: parsed_input,
            input_encoding: partial.input_encoding.clone(),
            output: None,
            raw_input: Some(Value::String(partial.text.clone())),
            error_text: None,
            preliminary: None,
            provider_executed: None,
            title: partial.title.clone(),
            tool_metadata: partial.tool_metadata.clone(),
            provider_metadata: None,
        },
        None,
    );

    Ok(())
}

fn handle_tool_input(
    kind: &str,
    chunk: &Map<String, Value>,
    parts: &mut Vec<Value>,
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let name = req_str(chunk, "toolName")?;
    let is_error = kind == "tool-input-error";

    let dynamic = if is_error {
        let start = current_step_start(parts);
        parts[start..]
            .iter()
            .find(|part| {
                is_tool_part(part)
                    && part.get("toolCallId").and_then(Value::as_str) == Some(id.as_str())
            })
            .map_or_else(
                || opt_bool(chunk, "dynamic").unwrap_or(false),
                |part| part.get("type").and_then(Value::as_str) == Some("dynamic-tool"),
            )
    } else {
        opt_bool(chunk, "dynamic").unwrap_or(false)
    };

    upsert_tool_part(
        parts,
        ToolUpdate {
            tool_call_id: id,
            tool_name: name,
            dynamic,
            state: if is_error {
                "output-error"
            } else {
                "input-available"
            },
            input: chunk.get("input").cloned(),
            input_encoding: None,
            output: None,
            raw_input: None,
            error_text: is_error.then(|| opt_str(chunk, "errorText")).flatten(),
            preliminary: None,
            provider_executed: opt_bool(chunk, "providerExecuted"),
            title: opt_str(chunk, "title"),
            tool_metadata: opt_val(chunk, "toolMetadata"),
            provider_metadata: opt_val(chunk, "providerMetadata"),
        },
        None,
    );

    Ok(())
}

fn handle_tool_output(
    kind: &str,
    chunk: &Map<String, Value>,
    parts: &mut Vec<Value>,
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let idx = find_tool_index(parts, &id).ok_or(())?;
    let existing = parts[idx].as_object().ok_or(())?.clone();
    let dynamic = existing.get("type").and_then(Value::as_str) == Some("dynamic-tool");
    let name = tool_name_of(&existing, dynamic)?;
    let is_error = kind == "tool-output-error";

    upsert_tool_part(
        parts,
        ToolUpdate {
            tool_call_id: id,
            tool_name: name,
            dynamic,
            state: if is_error {
                "output-error"
            } else {
                "output-available"
            },
            input: existing.get("input").cloned(),
            input_encoding: None,
            output: (!is_error).then(|| chunk.get("output").cloned()).flatten(),
            raw_input: (is_error && !dynamic)
                .then(|| existing.get("rawInput").cloned())
                .flatten(),
            error_text: is_error.then(|| opt_str(chunk, "errorText")).flatten(),
            preliminary: (!is_error)
                .then(|| opt_bool(chunk, "preliminary"))
                .flatten(),
            provider_executed: opt_bool(chunk, "providerExecuted"),
            title: opt_str(&existing, "title"),
            tool_metadata: opt_val(chunk, "toolMetadata")
                .or_else(|| opt_val(&existing, "toolMetadata")),
            provider_metadata: opt_val(chunk, "providerMetadata"),
        },
        Some(idx),
    );

    Ok(())
}

fn tool_name_of(existing: &Map<String, Value>, dynamic: bool) -> Result<String, ()> {
    if dynamic {
        req_str(existing, "toolName")
    } else {
        existing
            .get("type")
            .and_then(Value::as_str)
            .and_then(|kind| kind.strip_prefix("tool-"))
            .map(str::to_owned)
            .ok_or(())
    }
}

fn req_str(map: &Map<String, Value>, key: &str) -> Result<String, ()> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(())
}

fn opt_str(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn opt_bool(map: &Map<String, Value>, key: &str) -> Option<bool> {
    map.get(key).and_then(Value::as_bool)
}

fn opt_val(map: &Map<String, Value>, key: &str) -> Option<Value> {
    map.get(key).filter(|val| !val.is_null()).cloned()
}
