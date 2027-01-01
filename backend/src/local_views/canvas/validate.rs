use super::super::io::CANVAS_JSON_LIMIT;
use super::super::{LocalViewError, LocalViewResult};
use serde_json::{Map, Value};
use std::collections::HashSet;

const ELEMENT_TYPES: [&str; 10] = [
    "rectangle",
    "ellipse",
    "diamond",
    "text",
    "arrow",
    "line",
    "freedraw",
    "image",
    "frame",
    "magicframe",
];

const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

pub(super) fn validate_canvas_name(name: &str) -> LocalViewResult<()> {
    let bytes = name.as_bytes();
    let valid = (1..=80).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && !matches!(name, "index" | "settings");

    if !valid {
        return Err(LocalViewError::bad_request(
            "Invalid canvas name: use 1–80 letters, digits, hyphens or underscores.",
        ));
    }

    Ok(())
}

pub(super) fn validate_scene(value: &Value) -> LocalViewResult<()> {
    let Some(scene) = value.as_object() else {
        return Err(LocalViewError::bad_request("Malformed canvas scene."));
    };

    let name = scene
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| LocalViewError::bad_request("Malformed canvas scene."))?;
    validate_canvas_name(name)?;

    let valid_header = scene.get("type").and_then(Value::as_str) == Some("excalidraw")
        && scene.get("version").and_then(Value::as_u64) == Some(2)
        && scene.get("updatedAt").and_then(Value::as_str).is_some()
        && scene
            .get("revision")
            .and_then(Value::as_u64)
            .is_some_and(|rev| rev <= MAX_SAFE_INTEGER);

    let Some(elements) = scene.get("elements").and_then(Value::as_array) else {
        return Err(LocalViewError::bad_request(
            "Malformed canvas scene or revision.",
        ));
    };

    if !valid_header || elements.len() > 10_000 {
        return Err(LocalViewError::bad_request(
            "Malformed canvas scene or revision.",
        ));
    }

    let mut seen_ids = HashSet::with_capacity(elements.len());
    for element in elements {
        let id = validate_element(element)?;
        if !seen_ids.insert(id) {
            return Err(LocalViewError::bad_request("Duplicate canvas element ID."));
        }
    }

    if !scene.get("appState").is_some_and(Value::is_object) {
        return Err(LocalViewError::bad_request(
            "Malformed or oversized canvas scene.",
        ));
    }

    let Some(files) = scene.get("files").and_then(Value::as_object) else {
        return Err(LocalViewError::bad_request(
            "Malformed or oversized canvas scene.",
        ));
    };

    let encoded_len = serde_json::to_string(value)
        .map(|text| text.len() as u64)
        .unwrap_or(u64::MAX);
    if encoded_len > CANVAS_JSON_LIMIT {
        return Err(LocalViewError::bad_request(
            "Malformed or oversized canvas scene.",
        ));
    }

    validate_files(files)
}

fn validate_element(value: &Value) -> LocalViewResult<&str> {
    let Some(el) = value.as_object() else {
        return Err(LocalViewError::bad_request("Malformed canvas element."));
    };

    let id = el
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 160)
        .ok_or_else(|| LocalViewError::bad_request("Malformed canvas element."))?;

    let kind = el
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| ELEMENT_TYPES.contains(kind))
        .ok_or_else(|| LocalViewError::bad_request("Malformed canvas element."))?;

    let valid_core = finite_f64(el.get("x")).is_some()
        && finite_f64(el.get("y")).is_some()
        && finite_f64(el.get("width")).is_some_and(|w| w >= 0.0)
        && finite_f64(el.get("height")).is_some_and(|h| h >= 0.0)
        && el.get("version").and_then(Value::as_i64).is_some()
        && el.get("isDeleted").and_then(Value::as_bool).is_some()
        && el.get("text").is_none_or(Value::is_string);

    if !valid_core {
        return Err(LocalViewError::bad_request("Malformed canvas element."));
    }

    let valid_style = finite_f64(el.get("angle")).is_some()
        && finite_f64(el.get("strokeWidth")).is_some()
        && finite_f64(el.get("opacity")).is_some()
        && el
            .get("groupIds")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().all(Value::is_string));

    if !valid_style {
        return Err(LocalViewError::bad_request(
            "Malformed canvas element style.",
        ));
    }

    if matches!(kind, "arrow" | "line" | "freedraw") {
        validate_points(el.get("points"))?;
    }

    validate_bindings(el)?;

    if el
        .get("link")
        .is_some_and(|link| !link.is_null() && link.as_str() != Some(""))
    {
        return Err(LocalViewError::bad_request(
            "External links are not supported on local canvases.",
        ));
    }

    Ok(id)
}

fn validate_bindings(el: &Map<String, Value>) -> LocalViewResult<()> {
    for key in ["startBinding", "endBinding"] {
        if let Some(binding) = el.get(key).filter(|val| !val.is_null()) {
            let valid = binding.as_object().is_some_and(|obj| {
                obj.get("elementId").and_then(Value::as_str).is_some()
                    && finite_f64(obj.get("focus")).is_some()
                    && finite_f64(obj.get("gap")).is_some()
            });
            if !valid {
                return Err(LocalViewError::bad_request(
                    "Malformed canvas arrow binding.",
                ));
            }
        }
    }

    Ok(())
}

fn validate_points(value: Option<&Value>) -> LocalViewResult<()> {
    let valid = value.and_then(Value::as_array).is_some_and(|points| {
        !points.is_empty()
            && points.iter().all(|point| {
                point.as_array().is_some_and(|pair| {
                    pair.len() == 2
                        && finite_f64(pair.first()).is_some()
                        && finite_f64(pair.get(1)).is_some()
                })
            })
    });

    if !valid {
        return Err(LocalViewError::bad_request(
            "Malformed canvas element points.",
        ));
    }

    Ok(())
}

fn validate_files(files: &Map<String, Value>) -> LocalViewResult<()> {
    for file in files.values() {
        let valid = file
            .as_object()
            .and_then(|obj| obj.get("dataURL"))
            .and_then(Value::as_str)
            .is_some_and(|url| {
                [
                    "data:image/png;base64,",
                    "data:image/jpeg;base64,",
                    "data:image/gif;base64,",
                    "data:image/webp;base64,",
                    "data:image/svg+xml;base64,",
                ]
                .iter()
                .any(|prefix| url.starts_with(prefix))
            });

        if !valid {
            return Err(LocalViewError::bad_request(
                "Canvas files must be embedded image data.",
            ));
        }
    }

    Ok(())
}

fn finite_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}
