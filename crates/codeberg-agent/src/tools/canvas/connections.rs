//! Reconnection of arrow endpoints, bindings, and bound text labels.

use super::connections_labels::position_label;
use super::elements::{bump, codeberg_data};
use super::error::{CanvasError, CanvasResult};
use super::groups::{elem_id, is_deleted};
use super::paths::{route, set_points};
use super::types::Element;
use serde_json::{json, Value};

/// Recompute `boundElements`, arrow routes/bindings, and bound label placement.
pub fn reconnect(elements: &mut [Element]) -> CanvasResult<()> {
    for el in elements.iter_mut() {
        if !is_deleted(el) {
            el.insert("boundElements".to_owned(), json!([]));
        }
    }

    let arrow_ids: Vec<String> = elements
        .iter()
        .filter(|el| !is_deleted(el) && el.get("type").and_then(Value::as_str) == Some("arrow"))
        .map(|el| elem_id(el).to_owned())
        .collect();

    for arrow_id in arrow_ids {
        connect_arrow(elements, &arrow_id)?;
    }

    let label_ids: Vec<String> = elements
        .iter()
        .filter(|el| {
            !is_deleted(el)
                && el.get("type").and_then(Value::as_str) == Some("text")
                && el
                    .get("containerId")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
        })
        .map(|el| elem_id(el).to_owned())
        .collect();

    for label_id in label_ids {
        position_label(elements, &label_id);
    }

    Ok(())
}

fn connect_arrow(elements: &mut [Element], arrow_id: &str) -> CanvasResult<()> {
    let Some(arrow_idx) = elements.iter().position(|el| elem_id(el) == arrow_id) else {
        return Ok(());
    };

    let data = codeberg_data(&elements[arrow_idx]);
    let from = data
        .from
        .or_else(|| binding_id(&elements[arrow_idx], "startBinding"));
    let to = data
        .to
        .or_else(|| binding_id(&elements[arrow_idx], "endBinding"));

    let (Some(from_id), Some(to_id)) = (from, to) else {
        return Ok(());
    };

    let Some(start) = elements
        .iter()
        .find(|el| !is_deleted(el) && elem_id(el) == from_id)
    else {
        return Err(CanvasError::InvalidRequest(format!(
            "Unknown arrow endpoint: {from_id}"
        )));
    };

    let Some(end) = elements
        .iter()
        .find(|el| !is_deleted(el) && elem_id(el) == to_id)
    else {
        return Err(CanvasError::InvalidRequest(format!(
            "Unknown arrow endpoint: {to_id}"
        )));
    };

    let arrow_type = data.arrow_type.as_deref().unwrap_or("straight");
    let pts = route(start, end, arrow_type);
    let arrow = &mut elements[arrow_idx];

    set_points(arrow, &pts);
    arrow.insert(
        "startBinding".to_owned(),
        json!({ "elementId": from_id, "focus": 0, "gap": 8 }),
    );
    arrow.insert(
        "endBinding".to_owned(),
        json!({ "elementId": to_id, "focus": 0, "gap": 8 }),
    );

    if arrow_type == "curved" {
        arrow.insert("roundness".to_owned(), json!({ "type": 2 }));
    } else if arrow_type == "elbow" {
        arrow.insert("roundness".to_owned(), Value::Null);
    }

    bump(arrow);

    for endpoint_id in [from_id, to_id] {
        push_bound_element(elements, &endpoint_id, arrow_id, "arrow");
    }

    Ok(())
}

fn binding_id(el: &Element, key: &str) -> Option<String> {
    el.get(key)
        .and_then(Value::as_object)
        .and_then(|b| b.get("elementId"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub(super) fn push_bound_element(
    elements: &mut [Element],
    owner_id: &str,
    child_id: &str,
    kind: &str,
) {
    let Some(owner) = elements
        .iter_mut()
        .find(|el| !is_deleted(el) && elem_id(el) == owner_id)
    else {
        return;
    };

    let entry = json!({ "id": child_id, "type": kind });

    match owner.get_mut("boundElements").and_then(Value::as_array_mut) {
        Some(arr) => arr.push(entry),
        None => {
            owner.insert("boundElements".to_owned(), json!([entry]));
        }
    }
}
