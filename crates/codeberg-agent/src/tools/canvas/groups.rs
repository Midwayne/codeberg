//! Group/frame boundary fitting, hierarchy walks, and z-order insertion helpers.

use super::elements::{bump, codeberg_data, is_linear_type};
use super::types::Element;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const GROUP_PADDING_SIDE: f64 = 32.0;
pub const GROUP_PADDING_TOP: f64 = 56.0;

pub fn is_frame(element: &Element) -> bool {
    matches!(
        element.get("type").and_then(Value::as_str),
        Some("frame" | "magicframe")
    )
}

/// Return true for `role=boundary` areas and Excalidraw frames.
pub fn is_boundary(element: &Element) -> bool {
    codeberg_data(element).role.as_deref() == Some("boundary") || is_frame(element)
}

/// Return true for arrows, lines, and freedraw strokes.
pub fn is_linear(element: &Element) -> bool {
    element
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(is_linear_type)
}

pub fn is_deleted(element: &Element) -> bool {
    element
        .get("isDeleted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn elem_id(element: &Element) -> &str {
    element.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn has_container(element: &Element) -> bool {
    element
        .get("containerId")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
}

/// Collect enclosing boundary IDs innermost first, stopping on cycles.
pub fn ancestors(element: &Element, by_id: &HashMap<String, &Element>) -> Vec<String> {
    let self_id = elem_id(element);
    let mut chain = Vec::new();
    let mut current = codeberg_data(element).group;

    while let Some(group) = current {
        if group.is_empty() || group == self_id || chain.contains(&group) {
            break;
        }

        let Some(parent) = by_id.get(&group) else {
            break;
        };

        chain.push(group);
        current = codeberg_data(parent).group;
    }

    chain
}

/// Resize boundaries around their members, innermost first.
pub fn fit_groups(elements: &mut [Element], exact: bool) {
    let mut boundary_depths: Vec<(String, usize, bool)> = {
        let by_id: HashMap<String, &Element> = elements
            .iter()
            .filter(|el| !is_deleted(el) && !has_container(el))
            .map(|el| (elem_id(el).to_owned(), el))
            .collect();

        elements
            .iter()
            .filter(|el| !is_deleted(el) && !has_container(el) && is_boundary(el))
            .map(|el| {
                (
                    elem_id(el).to_owned(),
                    ancestors(el, &by_id).len(),
                    is_frame(el),
                )
            })
            .collect()
    };

    boundary_depths.sort_by_key(|a| std::cmp::Reverse(a.1));

    for (boundary_id, _, frame) in boundary_depths {
        let member_ids: Vec<String> = elements
            .iter()
            .filter(|el| {
                !is_deleted(el)
                    && !has_container(el)
                    && !is_linear(el)
                    && elem_id(el) != boundary_id
                    && codeberg_data(el).group.as_deref() == Some(boundary_id.as_str())
            })
            .map(|el| elem_id(el).to_owned())
            .collect();

        if !member_ids.is_empty() {
            fit_boundary(elements, &boundary_id, &member_ids, exact);
        }

        if frame {
            adopt_frame_members(elements, &boundary_id, &member_ids);
        }
    }
}

fn fit_boundary(elements: &mut [Element], boundary_id: &str, member_ids: &[String], exact: bool) {
    let id_set: HashSet<&str> = member_ids.iter().map(String::as_str).collect();
    let mut left = f64::INFINITY;
    let mut top = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let mut bottom = f64::NEG_INFINITY;

    for el in elements.iter() {
        if !id_set.contains(elem_id(el)) {
            continue;
        }

        let (x, y, w, h) = bounds(el);
        left = left.min(x - GROUP_PADDING_SIDE);
        top = top.min(y - GROUP_PADDING_TOP);
        right = right.max(x + w + GROUP_PADDING_SIDE);
        bottom = bottom.max(y + h + GROUP_PADDING_SIDE);
    }

    let Some(boundary) = elements.iter_mut().find(|el| elem_id(el) == boundary_id) else {
        return;
    };

    let (bx, by, bw, bh) = bounds(boundary);
    let version = boundary.get("version").and_then(Value::as_i64).unwrap_or(1);

    if !exact && version > 1 {
        left = left.min(bx);
        top = top.min(by);
        right = right.max(bx + bw);
        bottom = bottom.max(by + bh);
    }

    let nw = right - left;
    let nh = bottom - top;

    if bx == left && by == top && bw == nw && bh == nh {
        return;
    }

    boundary.insert("x".to_owned(), json!(left));
    boundary.insert("y".to_owned(), json!(top));
    boundary.insert("width".to_owned(), json!(nw));
    boundary.insert("height".to_owned(), json!(nh));
    bump(boundary);
}

fn adopt_frame_members(elements: &mut [Element], frame_id: &str, member_ids: &[String]) {
    let id_set: HashSet<&str> = member_ids.iter().map(String::as_str).collect();

    for el in elements.iter_mut() {
        if is_deleted(el) || el.get("frameId").and_then(Value::as_str) == Some(frame_id) {
            continue;
        }

        let container = el.get("containerId").and_then(Value::as_str).unwrap_or("");

        if id_set.contains(elem_id(el)) || (!container.is_empty() && id_set.contains(container)) {
            el.insert("frameId".to_owned(), json!(frame_id));
            bump(el);
        }
    }
}

/// Boundaries render behind non-boundary shapes: place new boundaries after existing boundaries.
pub fn insertion_index(elements: &[Element], element: &Element) -> usize {
    if !is_boundary(element) {
        return elements.len();
    }

    elements
        .iter()
        .position(|existing| !is_boundary(existing))
        .unwrap_or(elements.len())
}

pub(crate) fn bounds(el: &Element) -> (f64, f64, f64, f64) {
    (
        el.get("x").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("y").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("width").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("height").and_then(Value::as_f64).unwrap_or(0.0),
    )
}
