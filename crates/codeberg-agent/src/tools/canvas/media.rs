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

    if svg.len() > MAX_SVG_BYTES || !is_safe_static_svg(svg) {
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

fn is_safe_static_svg(svg: &str) -> bool {
    static START_RE: OnceLock<Regex> = OnceLock::new();
    static FORBIDDEN_TAG_RE: OnceLock<Regex> = OnceLock::new();
    static FORBIDDEN_SCHEME_RE: OnceLock<Regex> = OnceLock::new();

    let start_re = START_RE
        .get_or_init(|| Regex::new(r"(?i)^(<\?xml[^>]*>\s*)?<svg[\s>]").expect("svg start regex"));
    let forbidden_tag_re = FORBIDDEN_TAG_RE.get_or_init(|| {
        Regex::new(
            r"(?i)<\s*(?:[a-z_][\w.-]*:)?(?:script|foreignObject|iframe|object|embed|set|animate(?:motion|transform)?)\b|<!\s*(?:doctype|entity)\b|\bon[a-z]+\s*=",
        )
        .expect("svg forbidden tag regex")
    });
    let forbidden_scheme_re = FORBIDDEN_SCHEME_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:javascript|vbscript)\s*:|data\s*:\s*text/html")
            .expect("svg forbidden scheme regex")
    });

    if !start_re.is_match(svg) || forbidden_tag_re.is_match(svg) {
        return false;
    }

    let decoded = decode_xml_char_refs(svg);
    let normalized: String = decoded
        .chars()
        .filter(|ch| !matches!(ch, '\0' | '\t' | '\n' | '\r'))
        .collect();

    !forbidden_scheme_re.is_match(svg) && !forbidden_scheme_re.is_match(&normalized)
}

fn decode_xml_char_refs(input: &str) -> String {
    static CHAR_REF_RE: OnceLock<Regex> = OnceLock::new();
    let re = CHAR_REF_RE.get_or_init(|| {
        Regex::new(r"&#(?:[xX]([0-9a-fA-F]+)|([0-9]+));?").expect("xml char ref regex")
    });

    re.replace_all(input, |caps: &regex::Captures<'_>| {
        let code = if let Some(hex) = caps.get(1) {
            u32::from_str_radix(hex.as_str(), 16).ok()
        } else if let Some(dec) = caps.get(2) {
            dec.as_str().parse::<u32>().ok()
        } else {
            None
        };

        code.and_then(char::from_u32)
            .map(|ch| ch.to_string())
            .unwrap_or_default()
    })
    .into_owned()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_namespaced_script_doctype_animation_and_encoded_schemes() {
        let unsafe_cases = [
            r#"<svg xmlns:s="http://www.w3.org/2000/svg"><s:script>alert(1)</s:script></svg>"#,
            r#"<svg><a href="&#106;avascript:alert(1)"><rect width="10" height="10"/></a></svg>"#,
            r#"<svg><a xlink:href="&#x6A;avascript:alert(1)"><rect/></a></svg>"#,
            r#"<svg><a href="j&#x09;avascript:alert(1)"><rect/></a></svg>"#,
            r#"<svg><a href="vbscript:msgbox(1)"><rect/></a></svg>"#,
            r#"<svg><a href="&#100;ata:text/html,hi"><rect/></a></svg>"#,
            r#"<svg><!DOCTYPE svg><rect/></svg>"#,
            r#"<svg><!ENTITY x "y"><rect/></svg>"#,
            r#"<svg><set attributeName="href" to="x"/></svg>"#,
            r#"<svg><s:animate attributeName="x" from="0" to="1"/></svg>"#,
        ];

        for svg in unsafe_cases {
            assert!(
                !is_safe_static_svg(svg),
                "expected unsafe SVG to be rejected: {svg}"
            );
        }

        assert!(is_safe_static_svg(
            r#"<svg viewBox="0 0 24 12"><rect width="24" height="12"/></svg>"#
        ));
    }
}
