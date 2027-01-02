//! Default element style/property builders and nonce/timestamp helpers.

use super::elements::is_linear_type;
use super::roles::RoleStyle;
use super::sizing::{shape_size, text_box};
use super::styles::SceneDefaults;
use super::types::ElementInput;
use serde_json::{json, Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub(super) fn apply_base_style(
    element: &mut Map<String, Value>,
    element_type: &str,
    style: Option<RoleStyle>,
    defaults: SceneDefaults,
) {
    let default_stroke = if is_linear_type(element_type) && element_type != "freedraw" {
        "#495057"
    } else {
        "#1e1e1e"
    };

    element.insert(
        "strokeColor".to_owned(),
        Value::String(style.map_or(default_stroke, |s| s.stroke_color).to_owned()),
    );
    element.insert(
        "backgroundColor".to_owned(),
        Value::String(
            style
                .map_or("transparent", |s| s.background_color)
                .to_owned(),
        ),
    );
    element.insert("fillStyle".to_owned(), Value::String("solid".to_owned()));
    element.insert(
        "strokeWidth".to_owned(),
        json!(style.and_then(|s| s.stroke_width).unwrap_or(2)),
    );
    element.insert(
        "strokeStyle".to_owned(),
        Value::String(
            style
                .and_then(|s| s.stroke_style)
                .unwrap_or("solid")
                .to_owned(),
        ),
    );
    element.insert("roughness".to_owned(), json!(defaults.roughness));
    element.insert("opacity".to_owned(), json!(100));
}

pub(super) fn apply_type_properties(
    element: &mut Map<String, Value>,
    element_type: &str,
    input: &ElementInput,
    text: &str,
    font_size: f64,
    defaults: SceneDefaults,
) {
    match element_type {
        "text" => {
            element.insert("text".to_owned(), json!(text));
            element.insert("originalText".to_owned(), json!(text));
            element.insert("fontSize".to_owned(), json!(font_size));
            element.insert("fontFamily".to_owned(), json!(defaults.font_family));
            element.insert("textAlign".to_owned(), json!("center"));
            element.insert("verticalAlign".to_owned(), json!("middle"));
            element.insert("containerId".to_owned(), Value::Null);
            element.insert("autoResize".to_owned(), Value::Bool(true));
            element.insert("lineHeight".to_owned(), json!(1.25));
        }
        "arrow" | "line" => {
            let w = input.width.unwrap_or(220.0);
            let h = input.height.unwrap_or(0.0);
            element.insert("points".to_owned(), json!([[0.0, 0.0], [w, h]]));
            element.insert("lastCommittedPoint".to_owned(), Value::Null);
            element.insert("startBinding".to_owned(), Value::Null);
            element.insert("endBinding".to_owned(), Value::Null);
            element.insert("startArrowhead".to_owned(), Value::Null);
            element.insert(
                "endArrowhead".to_owned(),
                if element_type == "arrow" {
                    json!("arrow")
                } else {
                    Value::Null
                },
            );
            element.insert("elbowed".to_owned(), Value::Bool(false));
        }
        "freedraw" => {
            element.insert("points".to_owned(), json!([[0.0, 0.0]]));
            element.insert("pressures".to_owned(), json!([]));
            element.insert("simulatePressure".to_owned(), Value::Bool(true));
            element.insert("lastCommittedPoint".to_owned(), Value::Null);
        }
        "frame" => {
            element.insert(
                "name".to_owned(),
                input.text.as_ref().map(|t| json!(t)).unwrap_or(Value::Null),
            );
        }
        "image" => {
            element.insert("fileId".to_owned(), Value::Null);
            element.insert("status".to_owned(), json!("pending"));
            element.insert("scale".to_owned(), json!([1, 1]));
            element.insert("crop".to_owned(), Value::Null);
        }
        _ => {}
    }
}

pub(super) fn default_size(
    element_type: &str,
    input: &ElementInput,
    font_size: f64,
    text: &str,
) -> (f64, f64) {
    if is_linear_type(element_type) {
        return (input.width.unwrap_or(220.0), input.height.unwrap_or(0.0));
    }

    if element_type == "text" {
        let metrics = text_box(text, font_size, f64::MAX);
        return (
            input.width.unwrap_or(metrics.width.max(40.0)),
            input.height.unwrap_or(metrics.height.max(25.0)),
        );
    }

    let fitted = match input.text.as_deref() {
        Some(t) if !t.is_empty() && element_type != "frame" => {
            shape_size(element_type, t, font_size)
        }
        _ => (220.0, 80.0),
    };

    (
        input.width.unwrap_or(fitted.0),
        input.height.unwrap_or(fitted.1),
    )
}

pub(super) fn wrap_free_text(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            if line.chars().count() > 60 {
                text_box(line, 1.0, 56.0).lines.join("\n")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn random_nonce() -> u32 {
    let bytes = Uuid::new_v4().into_bytes();
    let raw = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    (raw % ((1 << 30) - 1)) + 1
}

pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
