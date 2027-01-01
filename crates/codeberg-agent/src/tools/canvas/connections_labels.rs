//! Bound text label wrapping, sizing, and positioning for shapes and arrows.

use super::connections::push_bound_element;
use super::elements::bump;
use super::groups::{bounds, elem_id, is_deleted};
use super::paths::{path_midpoint, Point};
use super::sizing::{inner_width, wrap_lines, CHAR_WIDTH, LINE_HEIGHT};
use super::types::Element;
use serde_json::{json, Value};

pub(super) fn position_label(elements: &mut [Element], label_id: &str) {
    let Some(label_idx) = elements.iter().position(|el| elem_id(el) == label_id) else {
        return;
    };

    let Some(container_id) = elements[label_idx]
        .get("containerId")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return;
    };

    let Some(container) = elements
        .iter()
        .find(|el| !is_deleted(el) && elem_id(el) == container_id)
        .cloned()
    else {
        return;
    };

    let c_type = container.get("type").and_then(Value::as_str).unwrap_or("");
    let (cx, cy, cw, ch) = bounds(&container);
    let label = &mut elements[label_idx];

    let font_size = if c_type == "arrow" {
        let fs = label
            .get("fontSize")
            .and_then(Value::as_f64)
            .unwrap_or(16.0);
        label.insert("fontSize".to_owned(), json!(fs));
        let original = label
            .get("originalText")
            .or_else(|| label.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let longest_word = original
            .split_whitespace()
            .map(|w| w.chars().count())
            .max()
            .unwrap_or(1)
            .max(1);
        let arrow_w = arrow_label_width(cw, ch);
        let limit = ((arrow_w / (fs * CHAR_WIDTH)).floor() as usize).max(longest_word);
        let wrapped = wrap_lines(&original, limit as f64).join("\n");
        label.insert("text".to_owned(), json!(wrapped));
        label.insert("autoResize".to_owned(), Value::Bool(false));
        fs
    } else {
        label
            .get("fontSize")
            .and_then(Value::as_f64)
            .unwrap_or(20.0)
    };

    let available = if c_type == "arrow" {
        arrow_label_width(cw, ch)
    } else {
        inner_width(c_type, cw)
    };

    let lines = if c_type == "arrow" {
        label
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .split('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    } else {
        let src = label
            .get("originalText")
            .or_else(|| label.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        wrap_lines(src, available / (font_size * CHAR_WIDTH))
    };

    let longest = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let natural = longest as f64 * font_size * CHAR_WIDTH;
    let lw = if c_type == "arrow" {
        natural
    } else {
        natural.min(available)
    }
    .max(20.0);
    let lh = (lines.len() as f64 * font_size * LINE_HEIGHT).max(25.0);

    label.insert("width".to_owned(), json!(lw));
    label.insert("height".to_owned(), json!(lh));

    if c_type == "arrow" {
        let pts = extract_points(&container);
        let [dx, dy] = path_midpoint(&pts);
        label.insert("x".to_owned(), json!(cx + dx - lw / 2.0));
        label.insert("y".to_owned(), json!(cy + dy - lh / 2.0));
    } else {
        let lx = match label.get("textAlign").and_then(Value::as_str) {
            Some("left") => cx + 16.0,
            Some("right") => cx + cw - 16.0 - lw,
            _ => cx + (cw - lw) / 2.0,
        };
        let ly = match label.get("verticalAlign").and_then(Value::as_str) {
            Some("top") => cy + 12.0,
            Some("bottom") => cy + ch - 12.0 - lh,
            _ => cy + (ch - lh) / 2.0,
        };
        label.insert("x".to_owned(), json!(lx));
        label.insert("y".to_owned(), json!(ly));
    }

    bump(label);
    push_bound_element(elements, &container_id, label_id, "text");
}

fn arrow_label_width(width: f64, height: f64) -> f64 {
    let min_w = if height > width { 176.0 } else { 32.0 };
    (width.hypot(height) - 64.0).clamp(min_w, 360.0)
}

fn extract_points(el: &Element) -> Vec<Point> {
    el.get("points")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|pt| {
                    let pair = pt.as_array()?;
                    Some([pair.first()?.as_f64()?, pair.get(1)?.as_f64()?])
                })
                .collect()
        })
        .unwrap_or_default()
}
