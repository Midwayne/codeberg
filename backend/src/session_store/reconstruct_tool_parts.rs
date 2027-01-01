//! Tool-part lookup, mutation, and deep metadata merge helpers for reconstruction.
use serde_json::{Map, Value};

pub(crate) struct PartialToolCall {
    pub text: String,
    pub input_encoding: Option<String>,
    pub tool_name: String,
    pub dynamic: bool,
    pub title: Option<String>,
    pub tool_metadata: Option<Value>,
}

pub(crate) struct ToolUpdate {
    pub tool_call_id: String,
    pub tool_name: String,
    pub dynamic: bool,
    pub state: &'static str,
    pub input: Option<Value>,
    pub input_encoding: Option<String>,
    pub output: Option<Value>,
    pub raw_input: Option<Value>,
    pub error_text: Option<String>,
    pub preliminary: Option<bool>,
    pub provider_executed: Option<bool>,
    pub title: Option<String>,
    pub tool_metadata: Option<Value>,
    pub provider_metadata: Option<Value>,
}

pub(crate) fn merge_objects(base: &Value, overrides: &Value) -> Value {
    let (Some(base_map), Some(over_map)) = (base.as_object(), overrides.as_object()) else {
        return overrides.clone();
    };

    let mut result = base_map.clone();
    for (key, value) in over_map {
        if matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
            continue;
        }

        let merged = match result.get(key) {
            Some(existing) if existing.is_object() && value.is_object() => {
                merge_objects(existing, value)
            }
            _ => value.clone(),
        };

        result.insert(key.clone(), merged);
    }

    Value::Object(result)
}

pub(crate) fn current_step_start(parts: &[Value]) -> usize {
    parts
        .iter()
        .rposition(|part| part.get("type").and_then(Value::as_str) == Some("step-start"))
        .map_or(0, |index| index + 1)
}

pub(crate) fn is_tool_part(part: &Value) -> bool {
    part.get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind == "dynamic-tool" || kind.starts_with("tool-"))
}

pub(crate) fn find_tool_index(parts: &[Value], tool_call_id: &str) -> Option<usize> {
    let start = current_step_start(parts);

    for (offset, part) in parts[start..].iter().enumerate() {
        if is_tool_part(part)
            && part.get("toolCallId").and_then(Value::as_str) == Some(tool_call_id)
        {
            return Some(start + offset);
        }
    }

    parts.iter().rposition(|part| {
        is_tool_part(part) && part.get("toolCallId").and_then(Value::as_str) == Some(tool_call_id)
    })
}

pub(crate) fn find_approval_index(parts: &[Value], approval_id: &str) -> Option<usize> {
    parts.iter().position(|part| {
        is_tool_part(part)
            && part
                .get("approval")
                .and_then(|approval| approval.get("id"))
                .and_then(Value::as_str)
                == Some(approval_id)
    })
}

pub(crate) fn upsert_tool_part(parts: &mut Vec<Value>, update: ToolUpdate, target: Option<usize>) {
    let start = current_step_start(parts);
    let existing_idx = target.or_else(|| {
        parts[start..]
            .iter()
            .position(|part| {
                let matches_kind = if update.dynamic {
                    part.get("type").and_then(Value::as_str) == Some("dynamic-tool")
                } else {
                    part.get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| kind.starts_with("tool-"))
                };
                matches_kind
                    && part.get("toolCallId").and_then(Value::as_str)
                        == Some(update.tool_call_id.as_str())
            })
            .map(|offset| start + offset)
    });

    if let Some(index) = existing_idx {
        if let Some(obj) = parts[index].as_object_mut() {
            apply_tool_fields(obj, update);
        }
        return;
    }

    let mut obj = Map::new();
    if update.dynamic {
        obj.insert("type".into(), Value::String("dynamic-tool".into()));
        obj.insert("toolName".into(), Value::String(update.tool_name.clone()));
    } else {
        obj.insert(
            "type".into(),
            Value::String(format!("tool-{}", update.tool_name)),
        );
    }
    obj.insert(
        "toolCallId".into(),
        Value::String(update.tool_call_id.clone()),
    );

    apply_tool_fields(&mut obj, update);
    parts.push(Value::Object(obj));
}

fn apply_tool_fields(obj: &mut Map<String, Value>, update: ToolUpdate) {
    obj.insert("state".into(), Value::String(update.state.into()));

    if update.dynamic {
        obj.insert("toolName".into(), Value::String(update.tool_name));
    } else {
        obj.insert(
            "type".into(),
            Value::String(format!("tool-{}", update.tool_name)),
        );
    }

    set_or_remove(obj, "input", update.input);
    set_or_remove(obj, "output", update.output);
    set_or_remove(obj, "errorText", update.error_text.map(Value::String));
    set_or_remove(obj, "rawInput", update.raw_input);
    set_or_remove(
        obj,
        "inputEncoding",
        update.input_encoding.map(Value::String),
    );
    set_or_remove(obj, "preliminary", update.preliminary.map(Value::Bool));

    if let Some(title) = update.title {
        obj.insert("title".into(), Value::String(title));
    }

    if let Some(meta) = update.tool_metadata {
        obj.insert("toolMetadata".into(), meta);
    }

    if let Some(executed) = update.provider_executed {
        obj.insert("providerExecuted".into(), Value::Bool(executed));
    }

    if let Some(meta) = update.provider_metadata {
        let key = if matches!(update.state, "output-available" | "output-error") {
            "resultProviderMetadata"
        } else {
            "callProviderMetadata"
        };
        obj.insert(key.into(), meta);
    }
}

fn set_or_remove(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(val) => {
            map.insert(key.into(), val);
        }
        None => {
            map.remove(key);
        }
    }
}
