//! Element factory, version bumping, and `customData.codeberg` accessors.

use super::elements_defaults::{
    apply_base_style, apply_type_properties, default_size, now_millis, random_nonce, wrap_free_text,
};
use super::error::{CanvasError, CanvasResult};
use super::paths::{custom_points, set_points};
use super::roles::role_style;
use super::styles::{roundness_for, shape_style, text_style, SceneDefaults};
use super::types::{CodebergData, Element, ElementInput};
use serde_json::{json, Value};
use uuid::Uuid;

pub(crate) use super::elements_defaults::now_millis as element_now_millis;

/// Read `element.customData.codeberg`, returning defaults when absent.
pub fn codeberg_data(element: &Element) -> CodebergData {
    element
        .get("customData")
        .and_then(Value::as_object)
        .and_then(|cd| cd.get("codeberg"))
        .and_then(|val| serde_json::from_value::<CodebergData>(val.clone()).ok())
        .unwrap_or_default()
}

/// Write `element.customData.codeberg` while preserving sibling `customData` keys.
pub fn set_codeberg_data(element: &mut Element, data: &CodebergData) {
    let mut custom_data = element
        .get("customData")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    if let Ok(encoded) = serde_json::to_value(data) {
        custom_data.insert("codeberg".to_owned(), encoded);
    }

    element.insert("customData".to_owned(), Value::Object(custom_data));
}

/// Construct a fully initialized Excalidraw element matching `agent/src/core/canvas/elements.ts`.
pub fn make_element(
    input: &ElementInput,
    index: usize,
    defaults: SceneDefaults,
) -> CanvasResult<Element> {
    let style = role_style(input.role.as_deref())?;
    let element_type = input
        .kind
        .as_deref()
        .or_else(|| style.map(|s| s.element_type))
        .unwrap_or("rectangle");

    let id = input
        .id
        .clone()
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    if !is_valid_element_id(&id) {
        return Err(CanvasError::InvalidRequest(
            "Invalid semantic element ID.".to_owned(),
        ));
    }

    let font_size = input
        .font_size
        .or_else(|| style.and_then(|s| s.font_size.map(f64::from)))
        .unwrap_or(20.0);

    let text = if element_type == "text" {
        wrap_free_text(input.text.as_deref().unwrap_or(""))
    } else {
        String::new()
    };

    let (width, height) = default_size(element_type, input, font_size, &text);
    let x = input.x.unwrap_or(100.0 + index as f64 * 280.0);
    let y = input.y.unwrap_or(100.0);

    let mut element = Element::new();
    element.insert("id".to_owned(), Value::String(id));
    element.insert("type".to_owned(), Value::String(element_type.to_owned()));
    element.insert("x".to_owned(), json!(x));
    element.insert("y".to_owned(), json!(y));
    element.insert("width".to_owned(), json!(width));
    element.insert("height".to_owned(), json!(height));
    element.insert("angle".to_owned(), json!(0.0));

    apply_base_style(&mut element, element_type, style, defaults);

    element.insert("groupIds".to_owned(), json!([]));
    element.insert("frameId".to_owned(), Value::Null);
    element.insert(
        "roundness".to_owned(),
        roundness_for(element_type, defaults.roundness),
    );
    element.insert("seed".to_owned(), json!(random_nonce()));
    element.insert("version".to_owned(), json!(1));
    element.insert("versionNonce".to_owned(), json!(random_nonce()));
    element.insert("isDeleted".to_owned(), Value::Bool(false));
    element.insert("boundElements".to_owned(), json!([]));
    element.insert("updated".to_owned(), json!(now_millis()));
    element.insert("link".to_owned(), Value::Null);
    element.insert("locked".to_owned(), Value::Bool(false));

    apply_type_properties(
        &mut element,
        element_type,
        input,
        &text,
        font_size,
        defaults,
    );

    let data = CodebergData {
        from: input.from.clone(),
        to: input.to.clone(),
        role: input.role.clone(),
        group: input.group.clone(),
        arrow_type: if element_type == "arrow" {
            input.arrow_type.clone()
        } else {
            None
        },
    };
    set_codeberg_data(&mut element, &data);

    for (k, v) in shape_style(input, element_type)? {
        element.insert(k, v);
    }

    if element_type == "text" {
        for (k, v) in text_style(input)? {
            element.insert(k, v);
        }
    }

    if is_linear_type(element_type) {
        if let Some(points) = &input.points {
            let rel = custom_points(points, input.closed.unwrap_or(false))?;
            let abs: Vec<[f64; 2]> = rel.into_iter().map(|[px, py]| [x + px, y + py]).collect();
            set_points(&mut element, &abs);
        }
    }

    Ok(element)
}

/// Increment Excalidraw element version, nonce, and updated timestamp.
pub fn bump(element: &mut Element) {
    let next_version = element.get("version").and_then(Value::as_i64).unwrap_or(0) + 1;
    element.insert("version".to_owned(), json!(next_version));
    element.insert("versionNonce".to_owned(), json!(random_nonce()));
    element.insert("updated".to_owned(), json!(now_millis()));
}

pub(crate) fn is_linear_type(element_type: &str) -> bool {
    matches!(element_type, "arrow" | "line" | "freedraw")
}

pub(crate) fn is_valid_element_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=120).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
