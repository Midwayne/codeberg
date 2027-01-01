//! Pure state-machine settlement for incomplete stream exchanges.
use super::salvage::interrupted_output;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

pub(crate) const INTERRUPTED_CALL_REASON: &str = "Search interrupted. This call has no delivered result; inspect the saved run outcomes before retrying.";

pub(crate) const RESTART_ERROR_TEXT: &str = "Server restarted. Saved tool outcomes are preserved; unfinished calls have uncertain outcomes. Start a new search to continue.";

struct OpenCall {
    name: String,
    available: bool,
    dynamic: Option<bool>,
    progress: Vec<Value>,
}

/// Closes open tool calls and text/reasoning blocks, then appends one restart
/// interruption notice unless an identical notice is already trailing.
pub(crate) fn recovery_chunks(events: &[Value]) -> Vec<Value> {
    let mut added = closing_chunks(events);
    let trailing = added.last().or_else(|| events.last());

    if !is_restart_notice(trailing) {
        added.push(json!({
            "type": "error",
            "errorText": RESTART_ERROR_TEXT,
        }));
    }

    added
}

/// Computes the exact closing chunks for any incomplete exchanges in `events`.
pub(crate) fn closing_chunks(events: &[Value]) -> Vec<Value> {
    let mut calls: IndexMap<String, OpenCall> = IndexMap::new();
    let mut streams: IndexMap<String, &'static str> = IndexMap::new();

    for event in events {
        track_event(event, &mut calls, &mut streams);
    }

    let mut closing = Vec::with_capacity(calls.len() + streams.len());

    for (tool_call_id, call) in calls {
        closing.push(closing_call_chunk(tool_call_id, call));
    }

    for (id, kind) in streams {
        closing.push(json!({
            "type": format!("{kind}-end"),
            "id": id,
        }));
    }

    closing
}

fn is_restart_notice(event: Option<&Value>) -> bool {
    let Some(object) = event.and_then(Value::as_object) else {
        return false;
    };

    object.get("type").and_then(Value::as_str) == Some("error")
        && object.get("errorText").and_then(Value::as_str) == Some(RESTART_ERROR_TEXT)
}

fn closing_call_chunk(tool_call_id: String, call: OpenCall) -> Value {
    if !call.available {
        return json!({
            "type": "tool-input-error",
            "toolCallId": tool_call_id,
            "toolName": call.name,
            "input": null,
            "errorText": INTERRUPTED_CALL_REASON,
            "dynamic": true,
        });
    }

    let mut chunk = Map::new();

    if let Some(output) = interrupted_output(&call.name, &call.progress) {
        chunk.insert("type".into(), Value::String("tool-output-available".into()));
        chunk.insert("toolCallId".into(), Value::String(tool_call_id));
        chunk.insert("output".into(), output);
    } else {
        chunk.insert("type".into(), Value::String("tool-output-error".into()));
        chunk.insert("toolCallId".into(), Value::String(tool_call_id));
        chunk.insert(
            "errorText".into(),
            Value::String(INTERRUPTED_CALL_REASON.into()),
        );
    }

    if let Some(dynamic) = call.dynamic {
        chunk.insert("dynamic".into(), Value::Bool(dynamic));
    }

    Value::Object(chunk)
}

fn track_event(
    event: &Value,
    calls: &mut IndexMap<String, OpenCall>,
    streams: &mut IndexMap<String, &'static str>,
) {
    let Some(object) = event.as_object() else {
        return;
    };
    let Some(kind) = object.get("type").and_then(Value::as_str) else {
        return;
    };

    match kind {
        "tool-input-start" | "tool-input-available" => {
            track_tool_start(kind, object, calls);
        }
        "tool-output-available" => {
            track_tool_output(object, calls);
        }
        "tool-input-error" | "tool-output-error" | "tool-output-denied" => {
            if let Some(id) = object.get("toolCallId").and_then(Value::as_str) {
                calls.shift_remove(id);
            }
        }
        "text-start" => {
            if let Some(id) = object.get("id").and_then(Value::as_str) {
                streams.insert(id.to_owned(), "text");
            }
        }
        "reasoning-start" => {
            if let Some(id) = object.get("id").and_then(Value::as_str) {
                streams.insert(id.to_owned(), "reasoning");
            }
        }
        "text-end" | "reasoning-end" => {
            if let Some(id) = object.get("id").and_then(Value::as_str) {
                streams.shift_remove(id);
            }
        }
        _ => {}
    }
}

fn track_tool_start(
    kind: &str,
    object: &Map<String, Value>,
    calls: &mut IndexMap<String, OpenCall>,
) {
    let Some(id) = object.get("toolCallId").and_then(Value::as_str) else {
        return;
    };
    let Some(name) = object.get("toolName").and_then(Value::as_str) else {
        return;
    };

    let progress = calls
        .get_mut(id)
        .map(|existing| std::mem::take(&mut existing.progress))
        .unwrap_or_default();

    let call = OpenCall {
        name: name.to_owned(),
        available: kind == "tool-input-available",
        dynamic: object.get("dynamic").and_then(Value::as_bool),
        progress,
    };

    calls.insert(id.to_owned(), call);
}

fn track_tool_output(object: &Map<String, Value>, calls: &mut IndexMap<String, OpenCall>) {
    let Some(id) = object.get("toolCallId").and_then(Value::as_str) else {
        return;
    };

    let preliminary = object
        .get("preliminary")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if preliminary {
        if let Some(call) = calls.get_mut(id) {
            call.progress
                .push(object.get("output").cloned().unwrap_or(Value::Null));
        }
    } else {
        calls.shift_remove(id);
    }
}
