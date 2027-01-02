//! Placement pass and title stacking for layered diagram layout.

use super::elements::{bump, codeberg_data};
use super::groups::{
    bounds, elem_id, has_container, is_deleted, is_linear, GROUP_PADDING_SIDE, GROUP_PADDING_TOP,
};
use super::layout::Lanes;
use super::types::Element;
use serde_json::json;
use std::collections::{HashMap, HashSet};

const ORIGIN: f64 = 100.0;
const MAIN_GAP: f64 = 150.0;
const CROSS_GAP: f64 = 64.0;
const LANE_GAP: f64 = 40.0;

pub(super) fn place(elements: &mut [Element], columns: &[Vec<String>], lanes: &Lanes, down: bool) {
    let sizes: HashMap<String, (f64, f64)> = elements
        .iter()
        .map(|el| {
            let (_, _, w, h) = bounds(el);
            (elem_id(el).to_owned(), if down { (h, w) } else { (w, h) })
        })
        .collect();

    let span = |ids: &[&String]| -> f64 {
        let total: f64 = ids
            .iter()
            .map(|id| sizes.get(*id).map_or(0.0, |s| s.1))
            .sum();
        total + CROSS_GAP * ids.len().saturating_sub(1) as f64
    };

    let depth_by_key: HashMap<&str, usize> =
        lanes.of.values().map(|(k, d)| (k.as_str(), *d)).collect();

    let mut offsets: HashMap<&str, (f64, f64)> = HashMap::new();
    let mut pos = ORIGIN;

    for (i, key) in lanes.order.iter().enumerate() {
        if i > 0 {
            let prev_d = depth_by_key
                .get(lanes.order[i - 1].as_str())
                .copied()
                .unwrap_or(0);
            let cur_d = depth_by_key.get(key.as_str()).copied().unwrap_or(0);
            pos += LANE_GAP + GROUP_PADDING_SIDE * prev_d as f64 + GROUP_PADDING_TOP * cur_d as f64;
        }

        let max_span = columns
            .iter()
            .map(|col| {
                let members: Vec<&String> = col
                    .iter()
                    .filter(|id| lanes.of.get(*id).is_some_and(|(k, _)| k == key))
                    .collect();
                span(&members)
            })
            .fold(0.0, f64::max);

        offsets.insert(key.as_str(), (pos, max_span));
        pos += max_span;
    }

    let mut main_pos = ORIGIN;

    for col in columns {
        let col_depth = col
            .iter()
            .map(|id| sizes.get(id).map_or(0.0, |s| s.0))
            .fold(0.0, f64::max);

        for key in &lanes.order {
            let members: Vec<&String> = col
                .iter()
                .filter(|id| lanes.of.get(*id).is_some_and(|(k, _)| k == key))
                .collect();

            let (start, lane_size) = offsets.get(key.as_str()).copied().unwrap_or((ORIGIN, 0.0));
            let mut cross_pos = start + (lane_size - span(&members)) / 2.0;

            for id in members {
                let (main_len, cross_len) = sizes.get(id).copied().unwrap_or((0.0, 0.0));
                let along = main_pos + (col_depth - main_len) / 2.0;

                if let Some(el) = elements.iter_mut().find(|e| elem_id(e) == id.as_str()) {
                    let (nx, ny) = if down {
                        (cross_pos, along)
                    } else {
                        (along, cross_pos)
                    };
                    el.insert("x".to_owned(), json!(nx));
                    el.insert("y".to_owned(), json!(ny));
                    bump(el);
                }

                cross_pos += cross_len + CROSS_GAP;
            }
        }

        main_pos += col_depth + MAIN_GAP;
    }
}

pub(super) fn place_titles(elements: &mut [Element]) {
    let title_ids: Vec<String> = elements
        .iter()
        .filter(|el| {
            !is_deleted(el)
                && !has_container(el)
                && codeberg_data(el).role.as_deref() == Some("title")
        })
        .map(|el| elem_id(el).to_owned())
        .collect();

    if title_ids.is_empty() {
        return;
    }

    let title_set: HashSet<&str> = title_ids.iter().map(String::as_str).collect();
    let mut left = f64::INFINITY;
    let mut top = f64::INFINITY;
    let mut has_body = false;

    for el in elements.iter() {
        if !is_deleted(el)
            && !has_container(el)
            && !is_linear(el)
            && !title_set.contains(elem_id(el))
        {
            let (x, y, _, _) = bounds(el);
            left = left.min(x);
            top = top.min(y);
            has_body = true;
        }
    }

    if !has_body {
        return;
    }

    let mut cursor = top - 40.0;

    for id in title_ids.into_iter().rev() {
        if let Some(el) = elements.iter_mut().find(|e| elem_id(e) == id) {
            let (_, _, _, h) = bounds(el);
            cursor -= h;
            el.insert("x".to_owned(), json!(left));
            el.insert("y".to_owned(), json!(cursor));
            bump(el);
            cursor -= 16.0;
        }
    }
}
