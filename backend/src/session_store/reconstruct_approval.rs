//! Tool-approval and denied-output chunk handlers for UIMessage reconstruction.
use super::reconstruct_tool_parts::{find_approval_index, find_tool_index};
use serde_json::{Map, Value};

pub(crate) fn handle_approval_request(
    chunk: &Map<String, Value>,
    parts: &mut [Value],
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let idx = find_tool_index(parts, &id).ok_or(())?;
    let approval_id = req_str(chunk, "approvalId")?;

    let mut approval = Map::new();
    approval.insert("id".into(), Value::String(approval_id));
    copy_opt(chunk, &mut approval, "approvalDescriptor", "descriptor");

    if let Some(val) = chunk.get("inputSchemaInput") {
        approval.insert("inputSchemaInput".into(), val.clone());
    }

    copy_opt(chunk, &mut approval, "reason", "requestReason");

    if chunk.get("isAutomatic").and_then(Value::as_bool) == Some(true) {
        approval.insert("isAutomatic".into(), Value::Bool(true));
    }

    copy_opt(chunk, &mut approval, "signature", "signature");

    if let Some(obj) = parts[idx].as_object_mut() {
        obj.insert("state".into(), Value::String("approval-requested".into()));
        obj.insert("approval".into(), Value::Object(approval));
    }

    Ok(())
}

pub(crate) fn handle_approval_response(
    chunk: &Map<String, Value>,
    parts: &mut [Value],
) -> Result<(), ()> {
    let approval_id = req_str(chunk, "approvalId")?;
    let idx = find_approval_index(parts, &approval_id).ok_or(())?;

    if let Some(obj) = parts[idx].as_object_mut() {
        let mut approval = obj
            .get("approval")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        approval.insert("id".into(), Value::String(approval_id));

        if let Some(val) = chunk.get("approved") {
            approval.insert("approved".into(), val.clone());
        }

        copy_opt(chunk, &mut approval, "reason", "reason");

        obj.insert("state".into(), Value::String("approval-responded".into()));
        obj.insert("approval".into(), Value::Object(approval));
        copy_opt(chunk, obj, "providerExecuted", "providerExecuted");
        copy_opt(chunk, obj, "providerMetadata", "callProviderMetadata");
    }

    Ok(())
}

pub(crate) fn handle_output_denied(
    chunk: &Map<String, Value>,
    parts: &mut [Value],
) -> Result<(), ()> {
    let id = req_str(chunk, "toolCallId")?;
    let idx = find_tool_index(parts, &id).ok_or(())?;

    if let Some(obj) = parts[idx].as_object_mut() {
        obj.insert("state".into(), Value::String("output-denied".into()));
    }

    Ok(())
}

fn req_str(map: &Map<String, Value>, key: &str) -> Result<String, ()> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(())
}

fn copy_opt(src: &Map<String, Value>, dst: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(val) = src.get(from).filter(|val| !val.is_null()) {
        dst.insert(to.into(), val.clone());
    }
}
