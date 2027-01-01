//! Bound label creation and restyling for shapes, arrows, and frames.

use super::elements::{bump, codeberg_data, make_element};
use super::error::{CanvasError, CanvasResult};
use super::roles::role_style;
use super::styles::SceneDefaults;
use super::types::{Element, ElementInput};
use serde_json::{json, Value};

/// Create or update the bound text label for a container shape or arrow.
pub fn set_label(
    elements: &mut Vec<Element>,
    container_id: &str,
    text: Option<&str>,
    style: &Element,
    defaults: SceneDefaults,
) -> CanvasResult<()> {
    let Some(container_idx) = elements
        .iter()
        .position(|el| el.get("id").and_then(Value::as_str) == Some(container_id))
    else {
        return Ok(());
    };

    let container_type = elements[container_idx]
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    if matches!(container_type.as_str(), "frame" | "magicframe") {
        if let Some(name) = text {
            elements[container_idx].insert("name".to_owned(), Value::String(name.to_owned()));
        }

        return Ok(());
    }

    if container_type == "text" {
        if let Some(next_text) = text {
            elements[container_idx].insert("text".to_owned(), json!(next_text));
            elements[container_idx].insert("originalText".to_owned(), json!(next_text));
        }

        for (k, v) in style {
            elements[container_idx].insert(k.clone(), v.clone());
        }

        return Ok(());
    }

    let label_idx = elements.iter().position(|el| {
        el.get("type").and_then(Value::as_str) == Some("text")
            && el.get("containerId").and_then(Value::as_str) == Some(container_id)
    });

    let target_idx = match label_idx {
        Some(idx) => idx,
        None => {
            let label_id = format!("{container_id}__label");

            if elements
                .iter()
                .any(|el| el.get("id").and_then(Value::as_str) == Some(&label_id))
            {
                return Err(CanvasError::InvalidRequest(
                    "Label ID already exists.".to_owned(),
                ));
            }

            let input = ElementInput {
                id: Some(label_id),
                kind: Some("text".to_owned()),
                text: Some(text.unwrap_or("").to_owned()),
                ..ElementInput::default()
            };

            let mut label = make_element(&input, 0, defaults)?;
            let frame_id = elements[container_idx]
                .get("frameId")
                .cloned()
                .unwrap_or(Value::Null);

            label.insert("containerId".to_owned(), json!(container_id));
            label.insert("frameId".to_owned(), frame_id);
            style_label(&mut label, &elements[container_idx])?;

            elements.push(label);
            elements.len() - 1
        }
    };

    let label = &mut elements[target_idx];

    for (k, v) in style {
        label.insert(k.clone(), v.clone());
    }

    if let Some(next_text) = text {
        label.insert("text".to_owned(), json!(next_text));
        label.insert("originalText".to_owned(), json!(next_text));
    }

    label.insert("isDeleted".to_owned(), Value::Bool(false));
    bump(label);

    Ok(())
}

fn style_label(label: &mut Element, container: &Element) -> CanvasResult<()> {
    let container_type = container.get("type").and_then(Value::as_str).unwrap_or("");
    let role = codeberg_data(container).role;
    let role_preset = role_style(role.as_deref())?;

    let font_size = if container_type == "arrow" {
        16
    } else {
        role_preset.and_then(|s| s.font_size).unwrap_or(20)
    };

    let stroke = if container_type == "arrow" {
        "#343a40"
    } else {
        role_preset.map_or("#1e1e1e", |s| s.stroke_color)
    };

    let roughness = container.get("roughness").cloned().unwrap_or(json!(1));

    label.insert("fontSize".to_owned(), json!(font_size));
    label.insert("strokeColor".to_owned(), json!(stroke));
    label.insert("roughness".to_owned(), roughness);

    if role.as_deref() == Some("boundary") {
        label.insert("textAlign".to_owned(), json!("left"));
        label.insert("verticalAlign".to_owned(), json!("top"));
    }

    if role.as_deref() == Some("note") {
        label.insert("textAlign".to_owned(), json!("left"));
    }

    Ok(())
}
