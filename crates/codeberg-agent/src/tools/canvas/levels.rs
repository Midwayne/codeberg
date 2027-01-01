//! Directed graph level assignment for layered flow layout.

use super::groups::elem_id;
use super::types::Element;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Extract directed `(from, to)` edges from live bound arrows, excluding self-loops.
pub fn connections(live: &[&Element]) -> Vec<(String, String)> {
    live.iter()
        .filter(|el| el.get("type").and_then(Value::as_str) == Some("arrow"))
        .filter_map(|arrow| {
            let from = arrow
                .get("startBinding")
                .and_then(Value::as_object)
                .and_then(|b| b.get("elementId"))
                .and_then(Value::as_str)?;
            let to = arrow
                .get("endBinding")
                .and_then(Value::as_object)
                .and_then(|b| b.get("elementId"))
                .and_then(Value::as_str)?;

            if from.is_empty() || to.is_empty() || from == to {
                None
            } else {
                Some((from.to_owned(), to.to_owned()))
            }
        })
        .collect()
}

/// Assign longest-path levels over a DFS spanning order, ignoring cycle back-edges.
pub fn graph_levels(nodes: &[&Element], edges: &[(String, String)]) -> HashMap<String, usize> {
    let mut out: HashMap<String, Vec<String>> = nodes
        .iter()
        .map(|node| (elem_id(node).to_owned(), Vec::new()))
        .collect();

    for (from, to) in edges {
        if out.contains_key(to) {
            if let Some(adj) = out.get_mut(from) {
                adj.push(to.clone());
            }
        }
    }

    let incoming: HashSet<&str> = edges.iter().map(|(_, to)| to.as_str()).collect();
    let mut roots: Vec<String> = nodes
        .iter()
        .map(|n| elem_id(n))
        .filter(|id| !incoming.contains(id))
        .map(str::to_owned)
        .collect();

    for node in nodes {
        roots.push(elem_id(node).to_owned());
    }

    let mut state: HashMap<String, u8> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut kept: Vec<(String, String)> = Vec::new();

    for root in roots {
        if !state.contains_key(&root) {
            visit(&root, &out, &mut state, &mut order, &mut kept);
        }
    }

    let mut levels: HashMap<String, usize> =
        nodes.iter().map(|n| (elem_id(n).to_owned(), 0)).collect();

    for id in order.iter().rev() {
        let base = levels.get(id).copied().unwrap_or(0);

        for (from, to) in &kept {
            if from == id {
                let entry = levels.entry(to.clone()).or_insert(0);
                *entry = (*entry).max(base + 1);
            }
        }
    }

    levels
}

fn visit(
    id: &str,
    out: &HashMap<String, Vec<String>>,
    state: &mut HashMap<String, u8>,
    order: &mut Vec<String>,
    kept: &mut Vec<(String, String)>,
) {
    state.insert(id.to_owned(), 1);

    if let Some(neighbors) = out.get(id) {
        for next in neighbors {
            if state.get(next).copied() == Some(1) {
                continue;
            }

            kept.push((id.to_owned(), next.clone()));

            if !state.contains_key(next) {
                visit(next, out, state, order, kept);
            }
        }
    }

    state.insert(id.to_owned(), 2);
    order.push(id.to_owned());
}
