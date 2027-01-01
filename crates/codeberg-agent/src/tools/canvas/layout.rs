//! Size-aware layered diagram layout matching `agent/src/core/canvas/layout.ts`.

use super::elements::codeberg_data;
use super::error::{CanvasError, CanvasResult};
use super::groups::{
    ancestors, elem_id, fit_groups, has_container, is_boundary, is_deleted, is_linear,
};
use super::layout_place::{place, place_titles};
use super::levels::{connections, graph_levels};
use super::types::Element;
use std::collections::HashMap;

pub(super) struct Lanes {
    pub(super) of: HashMap<String, (String, usize)>,
    pub(super) order: Vec<String>,
}

/// Arrange nodes in `horizontal`, `vertical`, `flow`, or `flow-down` mode,
/// refitting boundaries and stacking titles above the top-left corner.
pub fn layout(elements: &mut [Element], mode: &str) -> CanvasResult<()> {
    if !matches!(mode, "horizontal" | "vertical" | "flow" | "flow-down") {
        return Err(CanvasError::InvalidRequest(
            "Invalid layout mode.".to_owned(),
        ));
    }

    let (columns, lanes) = {
        let live: Vec<&Element> = elements.iter().filter(|el| !is_deleted(el)).collect();
        let nodes: Vec<&Element> = live
            .iter()
            .copied()
            .filter(|el| {
                !has_container(el)
                    && !is_linear(el)
                    && !is_boundary(el)
                    && !matches!(codeberg_data(el).role.as_deref(), Some("title" | "note"))
            })
            .collect();

        let edges = connections(&live);
        let levels = if mode.starts_with("flow") {
            graph_levels(&nodes, &edges)
        } else {
            nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (elem_id(n).to_owned(), i))
                .collect()
        };

        let lanes = compute_lanes(&nodes, &live);
        let columns = order_columns(&nodes, &levels, &edges, &lanes);

        (columns, lanes)
    };

    let down = matches!(mode, "vertical" | "flow-down");
    place(elements, &columns, &lanes, down);
    fit_groups(elements, true);
    place_titles(elements);

    Ok(())
}

fn compute_lanes(nodes: &[&Element], live: &[&Element]) -> Lanes {
    let by_id: HashMap<String, &Element> = live
        .iter()
        .copied()
        .filter(|el| !has_container(el))
        .map(|el| (elem_id(el).to_owned(), el))
        .collect();

    let mut seen: Vec<String> = Vec::new();
    let mut of: HashMap<String, (String, usize)> = HashMap::new();
    let mut path_map: HashMap<String, Vec<String>> = HashMap::new();

    for node in nodes {
        let mut path = ancestors(node, &by_id);
        path.reverse();

        for id in &path {
            if !seen.contains(id) {
                seen.push(id.clone());
            }
        }

        let key = path.join("/");
        of.insert(elem_id(node).to_owned(), (key.clone(), path.len()));
        path_map.entry(key).or_insert(path);
    }

    let mut entries: Vec<(String, Vec<usize>)> = path_map
        .into_iter()
        .map(|(key, path)| {
            let ranks = path
                .iter()
                .map(|id| seen.iter().position(|s| s == id).unwrap_or(usize::MAX))
                .collect();
            (key, ranks)
        })
        .collect();

    entries.sort_by(|a, b| a.1.cmp(&b.1));
    let order = entries.into_iter().map(|(k, _)| k).collect();

    Lanes { of, order }
}

fn order_columns(
    nodes: &[&Element],
    levels: &HashMap<String, usize>,
    edges: &[(String, String)],
    lanes: &Lanes,
) -> Vec<Vec<String>> {
    let lane_idx = |id: &str| {
        let key = lanes.of.get(id).map(|(k, _)| k.as_str()).unwrap_or("");
        lanes.order.iter().position(|k| k == key).unwrap_or(0)
    };

    let max_level = levels.values().copied().max().unwrap_or(0);
    let mut columns: Vec<Vec<String>> = vec![Vec::new(); max_level + 1];

    for node in nodes {
        let id = elem_id(node).to_owned();
        let lvl = levels.get(&id).copied().unwrap_or(0);
        columns[lvl].push(id);
    }

    columns.retain(|col| !col.is_empty());

    for col in &mut columns {
        col.sort_by_key(|id| lane_idx(id));
    }

    for sweep in 0..4 {
        let forward = sweep % 2 == 0;
        let indices: Vec<usize> = if forward {
            (1..columns.len()).collect()
        } else {
            (0..columns.len().saturating_sub(1)).rev().collect()
        };

        for idx in indices {
            let neighbor_idx = if forward { idx - 1 } else { idx + 1 };
            let neighbor = columns[neighbor_idx].clone();
            let centers: HashMap<String, f64> = columns[idx]
                .iter()
                .enumerate()
                .map(|(pos, id)| {
                    (
                        id.clone(),
                        barycenter(id, &neighbor, edges).unwrap_or(pos as f64),
                    )
                })
                .collect();

            columns[idx].sort_by(|a, b| {
                lane_idx(a).cmp(&lane_idx(b)).then_with(|| {
                    centers
                        .get(a)
                        .unwrap_or(&0.0)
                        .total_cmp(centers.get(b).unwrap_or(&0.0))
                })
            });
        }
    }

    columns
}

fn barycenter(node_id: &str, neighbors: &[String], edges: &[(String, String)]) -> Option<f64> {
    let mut sum = 0.0;
    let mut count = 0usize;

    for (idx, other) in neighbors.iter().enumerate() {
        let connected = edges
            .iter()
            .any(|(f, t)| (f == node_id && t == other) || (f == other && t == node_id));

        if connected {
            sum += idx as f64;
            count += 1;
        }
    }

    (count > 0).then_some(sum / count as f64)
}
