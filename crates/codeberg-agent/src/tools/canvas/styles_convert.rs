//! Input-to-Excalidraw shape and typography style converters.

use super::error::{CanvasError, CanvasResult};
use super::styles::{font_id, roundness_for};
use super::types::{Element, ElementInput};
use serde_json::{json, Value};
use std::f64::consts::PI;

/// Extract shape-level style overrides from `ElementInput`.
pub fn shape_style(input: &ElementInput, element_type: &str) -> CanvasResult<Element> {
    let mut style = Element::new();

    if let Some(v) = &input.stroke_color {
        style.insert("strokeColor".to_owned(), Value::String(v.clone()));
    }

    if let Some(v) = &input.background_color {
        style.insert("backgroundColor".to_owned(), Value::String(v.clone()));
    }

    if let Some(v) = &input.stroke_style {
        style.insert("strokeStyle".to_owned(), Value::String(v.clone()));
    }

    if let Some(v) = &input.fill_style {
        style.insert("fillStyle".to_owned(), Value::String(v.clone()));
    }

    if let Some(v) = input.stroke_width {
        style.insert("strokeWidth".to_owned(), json!(v));
    }

    if let Some(v) = input.roughness {
        style.insert("roughness".to_owned(), json!(v));
    }

    if let Some(v) = input.opacity {
        style.insert("opacity".to_owned(), json!(v));
    }

    if let Some(v) = &input.start_arrowhead {
        style.insert(
            "startArrowhead".to_owned(),
            v.as_ref().map(|s| json!(s)).unwrap_or(Value::Null),
        );
    }

    if let Some(v) = &input.end_arrowhead {
        style.insert(
            "endArrowhead".to_owned(),
            v.as_ref().map(|s| json!(s)).unwrap_or(Value::Null),
        );
    }

    if let Some(v) = input.locked {
        style.insert("locked".to_owned(), Value::Bool(v));
    }

    if let Some(deg) = input.angle {
        let rad = (deg % 360.0) * PI / 180.0;
        style.insert("angle".to_owned(), json!(rad));
    }

    if let Some(roundness) = &input.roundness {
        style.insert(
            "roundness".to_owned(),
            roundness_for(element_type, roundness),
        );
    }

    if let Some(ids) = &input.group_ids {
        validate_group_ids(ids)?;
        style.insert("groupIds".to_owned(), json!(ids));
    }

    Ok(style)
}

/// Extract typography overrides for free text or bound shape labels.
pub fn text_style(input: &ElementInput) -> CanvasResult<Element> {
    let mut style = Element::new();

    if let Some(size) = input.font_size {
        style.insert("fontSize".to_owned(), json!(size));
    }

    if let Some(id) = font_id(input.font_family.as_deref())? {
        style.insert("fontFamily".to_owned(), json!(id));
    }

    if let Some(align) = &input.text_align {
        style.insert("textAlign".to_owned(), Value::String(align.clone()));
    }

    if let Some(valign) = &input.vertical_align {
        style.insert("verticalAlign".to_owned(), Value::String(valign.clone()));
    }

    Ok(style)
}

fn validate_group_ids(ids: &[String]) -> CanvasResult<()> {
    for id in ids {
        let bytes = id.as_bytes();
        let valid = (1..=80).contains(&bytes.len())
            && bytes[0].is_ascii_alphanumeric()
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));

        if !valid {
            return Err(CanvasError::InvalidRequest(
                "groupIds must be short semantic IDs.".to_owned(),
            ));
        }
    }

    Ok(())
}
