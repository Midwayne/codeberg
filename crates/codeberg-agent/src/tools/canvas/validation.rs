//! Scene validation, portable `appState` filtering, and arrow binding normalization.

use super::error::{CanvasError, CanvasResult};
use super::types::{valid_canvas_name, Element, Scene};
use super::validation_rules::{validate_element, validate_files};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Maximum serialized canvas scene size matching `backend/src/local_views/io.rs`.
pub const CANVAS_JSON_LIMIT: u64 = 20_000_000;

/// Maximum JavaScript safe integer matching `backend/src/local_views/canvas/validate.rs`.
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

const PORTABLE_APP_STATE_KEYS: [&str; 7] = [
    "viewBackgroundColor",
    "gridSize",
    "gridStep",
    "gridModeEnabled",
    "currentItemRoughness",
    "currentItemFontFamily",
    "currentItemRoundness",
];

/// Validate a typed `Scene` against all invariants enforced by the Rust HTTP viewer.
pub fn validate_scene(scene: &Scene) -> CanvasResult<()> {
    let value = serde_json::to_value(scene)
        .map_err(|err| CanvasError::InvalidRequest(format!("Malformed canvas scene: {err}")))?;

    validate_scene_value(&value)
}

/// Validate a raw JSON scene value against the exact contract of `backend/src/local_views/canvas`.
pub fn validate_scene_value(value: &Value) -> CanvasResult<()> {
    let Some(scene) = value.as_object() else {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas scene.".to_owned(),
        ));
    };

    let name = scene
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| CanvasError::InvalidRequest("Malformed canvas scene.".to_owned()))?;
    valid_canvas_name(name)?;

    let valid_header = scene.get("type").and_then(Value::as_str) == Some("excalidraw")
        && scene.get("version").and_then(Value::as_u64) == Some(2)
        && scene.get("updatedAt").and_then(Value::as_str).is_some()
        && scene
            .get("revision")
            .and_then(Value::as_u64)
            .is_some_and(|rev| rev <= MAX_SAFE_INTEGER);

    let Some(elements) = scene.get("elements").and_then(Value::as_array) else {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas scene or revision.".to_owned(),
        ));
    };

    if !valid_header || elements.len() > 10_000 {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas scene or revision.".to_owned(),
        ));
    }

    let mut seen_ids = HashSet::with_capacity(elements.len());

    for element in elements {
        let id = validate_element(element)?;

        if !seen_ids.insert(id) {
            return Err(CanvasError::InvalidRequest(
                "Duplicate canvas element ID.".to_owned(),
            ));
        }
    }

    if !scene.get("appState").is_some_and(Value::is_object) {
        return Err(CanvasError::InvalidRequest(
            "Malformed or oversized canvas scene.".to_owned(),
        ));
    }

    let Some(files) = scene.get("files").and_then(Value::as_object) else {
        return Err(CanvasError::InvalidRequest(
            "Malformed or oversized canvas scene.".to_owned(),
        ));
    };

    let encoded_len = serde_json::to_string(value)
        .map(|text| text.len() as u64)
        .unwrap_or(u64::MAX);

    if encoded_len > CANVAS_JSON_LIMIT {
        return Err(CanvasError::InvalidRequest(
            "Malformed or oversized canvas scene.".to_owned(),
        ));
    }

    validate_files(files)
}

/// Keep only portable scene preferences, dropping browser selections and viewport state.
pub fn portable_app_state(state: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();

    for key in PORTABLE_APP_STATE_KEYS {
        if let Some(value) = state.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }

    out
}

/// Sync arrow `customData.codeberg.{from, to}` from browser `startBinding` / `endBinding`.
pub fn normalize_arrow_bindings(elements: &mut [Element]) {
    for obj in elements {
        if obj.get("type").and_then(Value::as_str) != Some("arrow") {
            continue;
        }

        let from = obj
            .get("startBinding")
            .and_then(Value::as_object)
            .and_then(|binding| binding.get("elementId"))
            .cloned();
        let to = obj
            .get("endBinding")
            .and_then(Value::as_object)
            .and_then(|binding| binding.get("elementId"))
            .cloned();

        let mut custom_data = obj
            .get("customData")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut codeberg = custom_data
            .get("codeberg")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        match from {
            Some(value) => {
                codeberg.insert("from".to_owned(), value);
            }
            None => {
                codeberg.remove("from");
            }
        }

        match to {
            Some(value) => {
                codeberg.insert("to".to_owned(), value);
            }
            None => {
                codeberg.remove("to");
            }
        }

        custom_data.insert("codeberg".to_owned(), Value::Object(codeberg));
        obj.insert("customData".to_owned(), Value::Object(custom_data));
    }
}
