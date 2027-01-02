//! Arrow routing (`straight`, `curved`, `elbow`) and linear point helpers.

use super::error::{CanvasError, CanvasResult};
use super::types::Element;
use serde_json::{json, Value};

pub type Point = [f64; 2];

const GAP: f64 = 8.0;

/// Compute absolute route points between two shapes.
pub fn route(start: &Element, end: &Element, arrow_type: &str) -> Vec<Point> {
    if arrow_type == "elbow" {
        return elbow(start, end);
    }

    let from = edge(start, end);
    let to = edge(end, start);

    if arrow_type != "curved" {
        return vec![from, to];
    }

    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let bend = 0.2;

    vec![
        from,
        [
            from[0] + dx / 2.0 - dy * bend,
            from[1] + dy / 2.0 + dx * bend,
        ],
        to,
    ]
}

fn rect(el: &Element) -> (f64, f64, f64, f64) {
    (
        el.get("x").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("y").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("width").and_then(Value::as_f64).unwrap_or(0.0),
        el.get("height").and_then(Value::as_f64).unwrap_or(0.0),
    )
}

fn center(el: &Element) -> Point {
    let (x, y, w, h) = rect(el);
    [x + w / 2.0, y + h / 2.0]
}

fn edge(source: &Element, target: &Element) -> Point {
    let (_, _, w, h) = rect(source);
    let [cx, cy] = center(source);
    let [tx, ty] = center(target);
    let dx = tx - cx;
    let dy = ty - cy;

    let denom_x = w / 2.0 + GAP;
    let denom_y = h / 2.0 + GAP;
    let scale = 1.0 / (dx.abs() / denom_x).max(dy.abs() / denom_y).max(1.0);

    [cx + dx * scale, cy + dy * scale]
}

fn elbow(start: &Element, end: &Element) -> Vec<Point> {
    let (_, _, sw, sh) = rect(start);
    let (_, _, ew, eh) = rect(end);
    let [sx, sy] = center(start);
    let [ex, ey] = center(end);

    if (ex - sx).abs() >= (ey - sy).abs() {
        let dir = if ex - sx >= 0.0 { 1.0 } else { -1.0 };
        let from = [sx + dir * (sw / 2.0 + GAP), sy];
        let to = [ex - dir * (ew / 2.0 + GAP), ey];
        let mid = (from[0] + to[0]) / 2.0;

        if from[1] == to[1] {
            vec![from, to]
        } else {
            vec![from, [mid, from[1]], [mid, to[1]], to]
        }
    } else {
        let dir = if ey - sy >= 0.0 { 1.0 } else { -1.0 };
        let from = [sx, sy + dir * (sh / 2.0 + GAP)];
        let to = [ex, ey - dir * (eh / 2.0 + GAP)];
        let mid = (from[1] + to[1]) / 2.0;

        if from[0] == to[0] {
            vec![from, to]
        } else {
            vec![from, [from[0], mid], [to[0], mid], to]
        }
    }
}

/// Store absolute points as Excalidraw origin `(x, y)` plus relative `points`, `width`, `height`.
pub fn set_points(element: &mut Element, points: &[Point]) {
    let Some(&[ox, oy]) = points.first() else {
        return;
    };

    let relative: Vec<Point> = points.iter().map(|[x, y]| [x - ox, y - oy]).collect();
    let min_x = relative.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let max_x = relative
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = relative.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let max_y = relative
        .iter()
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max);

    element.insert("x".to_owned(), json!(ox));
    element.insert("y".to_owned(), json!(oy));
    element.insert("points".to_owned(), json!(relative));
    element.insert("width".to_owned(), json!(max_x - min_x));
    element.insert("height".to_owned(), json!(max_y - min_y));
}

/// Validate caller-supplied relative points, optionally closing the polygon.
pub fn custom_points(points: &[Vec<f64>], closed: bool) -> CanvasResult<Vec<Point>> {
    if !(2..=2000).contains(&points.len()) {
        return Err(CanvasError::InvalidRequest(
            "points must be 2–2000 [x, y] pairs relative to the element origin.".to_owned(),
        ));
    }

    let mut path = Vec::with_capacity(points.len() + usize::from(closed));

    for pair in points {
        if pair.len() != 2 || !pair[0].is_finite() || !pair[1].is_finite() {
            return Err(CanvasError::InvalidRequest(
                "points must be 2–2000 [x, y] pairs relative to the element origin.".to_owned(),
            ));
        }

        path.push([pair[0], pair[1]]);
    }

    if closed {
        path.push(path[0]);
    }

    Ok(path)
}

/// Return the midpoint along a relative point array.
pub fn path_midpoint(points: &[Point]) -> Point {
    if points.is_empty() {
        return [0.0, 0.0];
    }

    let middle = (points.len() - 1) as f64 / 2.0;
    let a = points[middle.floor() as usize];
    let b = points[(middle.ceil() as usize).min(points.len() - 1)];

    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}
