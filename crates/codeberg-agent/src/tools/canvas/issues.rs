//! Diagram readability issue detection (overlaps, text overflow, group escapes).

use super::groups::{
    ancestors, bounds, elem_id, has_container, is_boundary, is_deleted, is_linear,
};
use super::sizing::label_fits;
use super::types::Element;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

const ISSUE_LIMIT: usize = 25;

/// Concrete readability issue surfaced in `canvas_get` and mutation responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasIssue {
    pub kind: String,
    pub ids: Vec<String>,
    pub message: String,
}

/// Inspect live canvas elements for overlapping nodes, overflowing labels, and group escapes.
pub fn find_issues(elements: &[Element]) -> Vec<CanvasIssue> {
    let live: Vec<&Element> = elements.iter().filter(|el| !is_deleted(el)).collect();
    let shapes: Vec<&Element> = live
        .iter()
        .copied()
        .filter(|el| !has_container(el) && !is_linear(el))
        .collect();

    let by_id: HashMap<String, &Element> = shapes
        .iter()
        .copied()
        .map(|el| (elem_id(el).to_owned(), el))
        .collect();

    let nodes: Vec<&Element> = shapes
        .iter()
        .copied()
        .filter(|el| !is_boundary(el))
        .collect();

    let boundaries: Vec<&Element> = shapes
        .iter()
        .copied()
        .filter(|el| is_boundary(el))
        .collect();

    let mut issues = Vec::new();
    issues.extend(overlaps(&nodes));
    issues.extend(overflows(&live, &by_id));
    issues.extend(group_problems(&nodes, &boundaries, &by_id));
    issues.truncate(ISSUE_LIMIT);

    issues
}

fn intersects(a: &Element, b: &Element) -> bool {
    let (ax, ay, aw, ah) = bounds(a);
    let (bx, by, bw, bh) = bounds(b);

    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

fn contains(outer: &Element, inner: &Element) -> bool {
    let (ox, oy, ow, oh) = bounds(outer);
    let (ix, iy, iw, ih) = bounds(inner);

    ix >= ox && iy >= oy && ix + iw <= ox + ow && iy + ih <= oy + oh
}

fn overlaps(nodes: &[&Element]) -> Vec<CanvasIssue> {
    let mut sorted = nodes.to_vec();
    sorted.sort_by(|a, b| bounds(a).0.total_cmp(&bounds(b).0));

    let mut issues = Vec::new();

    for i in 0..sorted.len() {
        if issues.len() >= ISSUE_LIMIT {
            break;
        }

        let a = sorted[i];
        let (ax, _, aw, _) = bounds(a);

        for b in &sorted[i + 1..] {
            if bounds(b).0 >= ax + aw {
                break;
            }

            if intersects(a, b) {
                let a_id = elem_id(a);
                let b_id = elem_id(b);
                issues.push(CanvasIssue {
                    kind: "overlap".to_owned(),
                    ids: vec![a_id.to_owned(), b_id.to_owned()],
                    message: format!("{a_id} overlaps {b_id}; move one apart."),
                });
            }
        }
    }

    issues
}

fn overflows(live: &[&Element], by_id: &HashMap<String, &Element>) -> Vec<CanvasIssue> {
    let mut issues = Vec::new();

    for label in live {
        let Some(container_id) = label
            .get("containerId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        let Some(container) = by_id.get(container_id) else {
            continue;
        };

        if is_boundary(container) || is_linear(container) {
            continue;
        }

        let text = label
            .get("originalText")
            .or_else(|| label.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let font_size = label
            .get("fontSize")
            .and_then(Value::as_f64)
            .unwrap_or(20.0);
        let c_type = container.get("type").and_then(Value::as_str).unwrap_or("");
        let (_, _, cw, ch) = bounds(container);

        if !label_fits(c_type, cw, ch, text, font_size) {
            issues.push(CanvasIssue {
                kind: "text-overflow".to_owned(),
                ids: vec![container_id.to_owned()],
                message: format!(
                    "Label of {container_id} does not fit {}×{}; enlarge the shape or shorten the text.",
                    cw.round(),
                    ch.round()
                ),
            });
        }
    }

    issues
}

fn group_problems(
    nodes: &[&Element],
    boundaries: &[&Element],
    by_id: &HashMap<String, &Element>,
) -> Vec<CanvasIssue> {
    let mut issues = Vec::new();

    for node in nodes {
        let node_id = elem_id(node);
        let chain = ancestors(node, by_id);

        if let Some(parent_id) = chain.first() {
            if let Some(parent) = by_id.get(parent_id) {
                if !contains(parent, node) {
                    issues.push(CanvasIssue {
                        kind: "outside-group".to_owned(),
                        ids: vec![node_id.to_owned(), parent_id.clone()],
                        message: format!("{node_id} sticks out of its group {parent_id}."),
                    });
                }
            }
        }

        for boundary in boundaries {
            let boundary_id = elem_id(boundary);

            if chain.iter().any(|id| id == boundary_id) || !intersects(boundary, node) {
                continue;
            }

            issues.push(CanvasIssue {
                kind: "outside-group".to_owned(),
                ids: vec![node_id.to_owned(), boundary_id.to_owned()],
                message: format!(
                    "{node_id} is not in group {boundary_id} but overlaps it; move it out or set group."
                ),
            });
        }
    }

    issues
}
