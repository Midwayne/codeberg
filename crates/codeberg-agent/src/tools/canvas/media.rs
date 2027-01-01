//! Embedded static SVG media attachment and orphan file pruning.

use super::elements::element_now_millis as now_millis;
use super::error::{CanvasError, CanvasResult};
use super::groups::is_deleted;
use super::types::{Element, ElementInput, Scene};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::OnceLock;

const MAX_SVG_BYTES: usize = 200_000;

/// Validate static SVG markup and embed it into `scene.files` as a base64 data URL.
pub fn attach_svg(
    scene: &mut Scene,
    element: &mut Element,
    input: &ElementInput,
) -> CanvasResult<()> {
    let svg = input.svg.as_deref().map(str::trim).unwrap_or("");

    if svg.is_empty() {
        return Err(CanvasError::InvalidRequest(
            "Image elements need svg markup.".to_owned(),
        ));
    }

    static START_RE: OnceLock<Regex> = OnceLock::new();
    static FORBIDDEN_RE: OnceLock<Regex> = OnceLock::new();

    let start_re = START_RE
        .get_or_init(|| Regex::new(r"(?i)^(<\?xml[^>]*>\s*)?<svg[\s>]").expect("svg start regex"));
    let forbidden_re = FORBIDDEN_RE.get_or_init(|| {
        Regex::new(
            r"(?i)<script|javascript:|<foreignObject|\bon[a-z]+\s*=|<(iframe|object|embed)\b",
        )
        .expect("svg forbidden regex")
    });

    if svg.len() > MAX_SVG_BYTES || !start_re.is_match(svg) || forbidden_re.is_match(svg) {
        return Err(CanvasError::InvalidRequest(
            "svg must be static SVG markup under 200 KB without scripts.".to_owned(),
        ));
    }

    let digest = Sha256::digest(svg.as_bytes());
    let id = hex::encode(digest)[..40].to_owned();

    if !scene.files.contains_key(&id) {
        let encoded = STANDARD.encode(svg.as_bytes());
        scene.files.insert(
            id.clone(),
            json!({
                "id": id,
                "mimeType": "image/svg+xml",
                "created": now_millis(),
                "dataURL": format!("data:image/svg+xml;base64,{encoded}"),
            }),
        );
    }

    let (vw, vh) = svg_size(svg);
    element.insert("fileId".to_owned(), Value::String(id));
    element.insert("status".to_owned(), json!("saved"));
    element.insert("scale".to_owned(), json!([1, 1]));
    element.insert("crop".to_owned(), Value::Null);
    element.insert("width".to_owned(), json!(input.width.unwrap_or(vw)));
    element.insert("height".to_owned(), json!(input.height.unwrap_or(vh)));

    Ok(())
}

/// Remove `scene.files` entries that no live element references.
pub fn prune_files(scene: &mut Scene) {
    let used: HashSet<String> = scene
        .elements
        .iter()
        .filter(|el| !is_deleted(el))
        .filter_map(|el| el.get("fileId").and_then(Value::as_str).map(str::to_owned))
        .collect();

    scene.files.retain(|id, _| used.contains(id));
}

fn svg_size(svg: &str) -> (f64, f64) {
    static VIEWBOX_RE: OnceLock<Regex> = OnceLock::new();
    let re = VIEWBOX_RE.get_or_init(|| {
        Regex::new(r#"(?i)viewBox\s*=\s*["']\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)"#)
            .expect("viewbox regex")
    });

    let Some(caps) = re.captures(svg) else {
        return (120.0, 120.0);
    };

    let width = caps[1].parse::<f64>().unwrap_or(0.0);
    let height = caps[2].parse::<f64>().unwrap_or(0.0);

    if width <= 0.0 || height <= 0.0 {
        return (120.0, 120.0);
    }

    let scale = 120.0 / width.max(height);
    ((width * scale).round(), (height * scale).round())
}
