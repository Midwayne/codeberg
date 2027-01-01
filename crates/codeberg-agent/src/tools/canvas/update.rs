//! Incremental element patching by semantic ID matching `agent/src/core/canvas/update.ts`.

use super::elements::{bump, codeberg_data, set_codeberg_data};
use super::error::{CanvasError, CanvasResult};
use super::groups::{elem_id, is_deleted};
use super::labels::set_label;
use super::media::attach_svg;
use super::paths::{custom_points, set_points};
use super::roles::role_style;
use super::styles::{scene_defaults, shape_style, text_style};
use super::types::{CodebergData, Element, ElementInput, Mutation, Scene};
use serde_json::{json, Value};

/// Patch elements in place; only supplied properties are updated.
pub fn update(scene: &mut Scene, input: &Mutation) -> CanvasResult<()> {
    let Some(items) = input.elements.as_deref().filter(|list| !list.is_empty()) else {
        return Err(CanvasError::InvalidRequest(
            "elements are required.".to_owned(),
        ));
    };

    let defaults = scene_defaults(&scene.app_state);

    for item in items {
        let Some(target_id) = item.id.as_deref() else {
            return Err(CanvasError::InvalidRequest(
                "Unknown element: missing id".to_owned(),
            ));
        };

        let Some(idx) = scene
            .elements
            .iter()
            .position(|el| !is_deleted(el) && elem_id(el) == target_id)
        else {
            return Err(CanvasError::InvalidRequest(format!(
                "Unknown element: {target_id}"
            )));
        };

        if let Some(role) = item.role.as_deref() {
            if let Some(style) = role_style(Some(role))? {
                let el = &mut scene.elements[idx];
                el.insert("strokeColor".to_owned(), json!(style.stroke_color));
                el.insert("backgroundColor".to_owned(), json!(style.background_color));
                el.insert(
                    "strokeStyle".to_owned(),
                    json!(style.stroke_style.unwrap_or("solid")),
                );
                el.insert(
                    "strokeWidth".to_owned(),
                    json!(style.stroke_width.unwrap_or(2)),
                );
            }
        }

        let el_type = scene.elements[idx]
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        let style_patch = shape_style(item, &el_type)?;
        let label_style = text_style(item)?;

        let mut element = scene.elements[idx].clone();

        if let Some(x) = item.x {
            element.insert("x".to_owned(), json!(x));
        }

        if let Some(y) = item.y {
            element.insert("y".to_owned(), json!(y));
        }

        if let Some(w) = item.width {
            element.insert("width".to_owned(), json!(w));
        }

        if let Some(h) = item.height {
            element.insert("height".to_owned(), json!(h));
        }

        for (k, v) in style_patch {
            element.insert(k, v);
        }

        if let Some(points) = &item.points {
            let ox = element.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let oy = element.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let rel = custom_points(points, item.closed.unwrap_or(false))?;
            let abs: Vec<[f64; 2]> = rel.into_iter().map(|[x, y]| [ox + x, oy + y]).collect();
            set_points(&mut element, &abs);
        }

        if item.svg.is_some() && el_type == "image" {
            attach_svg(scene, &mut element, item)?;
        }

        update_data(&mut element, item);
        scene.elements[idx] = element;

        if item.text.is_some() || !label_style.is_empty() {
            set_label(
                &mut scene.elements,
                target_id,
                item.text.as_deref(),
                &label_style,
                defaults,
            )?;
        }

        bump(&mut scene.elements[idx]);
    }

    Ok(())
}

fn update_data(element: &mut Element, item: &ElementInput) {
    let data = codeberg_data(element);
    let group = match &item.group {
        None => data.group,
        Some(g) if g.is_empty() => None,
        Some(g) => Some(g.clone()),
    };

    let from = item.from.clone().or(data.from).or_else(|| {
        element
            .get("startBinding")
            .and_then(Value::as_object)
            .and_then(|b| b.get("elementId"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    });

    let to = item.to.clone().or(data.to).or_else(|| {
        element
            .get("endBinding")
            .and_then(Value::as_object)
            .and_then(|b| b.get("elementId"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    });

    if item.group.is_some() {
        let current_frame = element.get("frameId").and_then(Value::as_str);

        if current_frame.is_some() && current_frame != group.as_deref() {
            element.insert("frameId".to_owned(), Value::Null);
        }
    }

    let next = CodebergData {
        from,
        to,
        role: item.role.clone().or(data.role),
        arrow_type: item.arrow_type.clone().or(data.arrow_type),
        group,
    };

    set_codeberg_data(element, &next);
}
