//! Canvas tool specifications and execution dispatcher.

use super::error::CanvasError;
use super::issues::find_issues;
use super::recovery::CanvasRecovery;
use super::schemas::canvas_schema;
use super::store::CanvasStore;
use super::types::Mutation;
use serde_json::{json, Value};

/// JSON Schema tool definition exposed by `canvas_tool_specs`.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

const OPERATIONS: [(&str, &str, &str); 7] = [
    (
        "get",
        "canvas_get",
        "Read compact entities and relationships, including the user's edits. Inspect before modifying; use revision on mutations.",
    ),
    (
        "add",
        "canvas_add",
        "Add shapes, text, arrows or lines using semantic IDs. Roles apply coordinated styling; arrows with from/to route automatically.",
    ),
    (
        "update",
        "canvas_update",
        "Patch elements by semantic ID. Only supplied properties change.",
    ),
    (
        "delete",
        "canvas_delete",
        "Delete elements by semantic ID, together with their labels and attached arrows.",
    ),
    (
        "clear",
        "canvas_clear",
        "Clear this chat's canvas. Inspect canvas_get first.",
    ),
    (
        "scene",
        "canvas_scene",
        "Set canvas background, grid, roughness, font family, and roundness defaults.",
    ),
    (
        "layout",
        "canvas_layout",
        "Size-aware layered layout: flow, flow-down, horizontal, or vertical.",
    ),
];

/// Return the 7 canvas tool definitions when enabled, or empty when disabled.
pub fn canvas_tool_specs(store: &CanvasStore) -> Vec<CanvasToolSpec> {
    if !store.available() {
        return Vec::new();
    }

    OPERATIONS
        .iter()
        .map(|(op, name, description)| CanvasToolSpec {
            name,
            description,
            input_schema: canvas_schema(op),
        })
        .collect()
}

/// Execute one canvas tool call (`get`, `add`, `update`, `delete`, `clear`, `scene`, `layout`).
pub fn execute_canvas_tool(
    store: &CanvasStore,
    chat_id: &str,
    operation: &str,
    args: &Value,
    recovery: &mut CanvasRecovery,
) -> Value {
    match run_canvas_op(store, chat_id, operation, args, recovery) {
        Ok(value) => value,
        Err(CanvasError::RevisionConflict {
            expected_revision,
            current_revision,
        }) => recovery.record_conflict(expected_revision, current_revision),
        Err(err) => json!({
            "error": err.to_string(),
            "code": err.code(),
            "status": err.status(),
        }),
    }
}

fn run_canvas_op(
    store: &CanvasStore,
    chat_id: &str,
    operation: &str,
    args: &Value,
    recovery: &CanvasRecovery,
) -> Result<Value, CanvasError> {
    let scoped = store.for_chat(chat_id)?;
    scoped.require_enabled()?;

    if args.get("name").is_some_and(|v| !v.is_null()) {
        return Err(CanvasError::InvalidRequest(
            "Canvas selection is automatic for this chat.".to_owned(),
        ));
    }

    scoped.ensure()?;

    if operation == "get" {
        let scene = scoped.current(None)?;
        let raw = args.get("raw").and_then(Value::as_bool).unwrap_or(false);

        if raw {
            return serde_json::to_value(scene)
                .map_err(|err| CanvasError::Unavailable(err.to_string()));
        }

        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(1, 200) as usize;

        return Ok(scoped.describe(&scene, offset, limit));
    }

    let mutation: Mutation = serde_json::from_value(args.clone())
        .map_err(|err| CanvasError::InvalidRequest(format!("Invalid canvas input: {err}")))?;

    if let Some(problem) = recovery.mutation_problem(mutation.revision) {
        return Ok(problem);
    }

    let scene = scoped.change(operation, &mutation)?;
    let issues = find_issues(&scene.elements);
    let mut summary = scoped.summary(&scene);

    if !issues.is_empty() {
        if let Some(map) = summary.as_object_mut() {
            map.insert("issues".to_owned(), json!(issues));
        }
    }

    Ok(summary)
}
