//! Element-level, binding, point, and embedded image validation rules.

use super::error::{CanvasError, CanvasResult};
use serde_json::{Map, Value};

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

pub(super) fn validate_element(value: &Value) -> CanvasResult<&str> {
    let Some(el) = value.as_object() else {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas element.".to_owned(),
        ));
    };

    let id = el
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 160)
        .ok_or_else(|| CanvasError::InvalidRequest("Malformed canvas element.".to_owned()))?;

    let kind = el
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| ELEMENT_TYPES.contains(kind))
        .ok_or_else(|| CanvasError::InvalidRequest("Malformed canvas element.".to_owned()))?;

    let valid_core = finite_f64(el.get("x")).is_some()
        && finite_f64(el.get("y")).is_some()
        && finite_f64(el.get("width")).is_some_and(|w| w >= 0.0)
        && finite_f64(el.get("height")).is_some_and(|h| h >= 0.0)
        && el.get("version").and_then(Value::as_i64).is_some()
        && el.get("isDeleted").and_then(Value::as_bool).is_some()
        && el.get("text").is_none_or(Value::is_string);

    if !valid_core {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas element.".to_owned(),
        ));
    }

    let valid_style = finite_f64(el.get("angle")).is_some()
        && finite_f64(el.get("strokeWidth")).is_some()
        && finite_f64(el.get("opacity")).is_some()
        && el
            .get("groupIds")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().all(Value::is_string));

    if !valid_style {
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas element style.".to_owned(),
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
        return Err(CanvasError::InvalidRequest(
            "External links are not supported on local canvases.".to_owned(),
        ));
    }

    Ok(id)
}

fn validate_bindings(el: &Map<String, Value>) -> CanvasResult<()> {
    for key in ["startBinding", "endBinding"] {
        if let Some(binding) = el.get(key).filter(|val| !val.is_null()) {
            let valid = binding.as_object().is_some_and(|obj| {
                obj.get("elementId").and_then(Value::as_str).is_some()
                    && finite_f64(obj.get("focus")).is_some()
                    && finite_f64(obj.get("gap")).is_some()
            });

            if !valid {
                return Err(CanvasError::InvalidRequest(
                    "Malformed canvas arrow binding.".to_owned(),
                ));
            }
        }
    }

    Ok(())
}

fn validate_points(value: Option<&Value>) -> CanvasResult<()> {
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
        return Err(CanvasError::InvalidRequest(
            "Malformed canvas element points.".to_owned(),
        ));
    }

    Ok(())
}

pub(super) fn validate_files(files: &Map<String, Value>) -> CanvasResult<()> {
    const PREFIXES: [&str; 5] = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/gif;base64,",
        "data:image/webp;base64,",
        "data:image/svg+xml;base64,",
    ];

    for file in files.values() {
        let valid = file
            .as_object()
            .and_then(|obj| obj.get("dataURL"))
            .and_then(Value::as_str)
            .is_some_and(|url| PREFIXES.iter().any(|prefix| url.starts_with(prefix)));

        if !valid {
            return Err(CanvasError::InvalidRequest(
                "Canvas files must be embedded image data.".to_owned(),
            ));
        }
    }

    Ok(())
}

fn finite_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}
