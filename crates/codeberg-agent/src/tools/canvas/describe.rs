//! Compact element style summaries omitting defaults for `canvas_get`.

use super::elements::codeberg_data;
use super::styles::font_name;
use super::types::Element;
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

/// Build a compact map of non-default styling fields for one entity.
pub fn style_summary(element: &Element) -> Map<String, Value> {
    let mut out = Map::new();
    let data = codeberg_data(element);
    let el_type = element.get("type").and_then(Value::as_str).unwrap_or("");
    let is_text = el_type == "text";

    insert_opt_str(&mut out, "role", data.role.as_deref());
    insert_opt_str(&mut out, "group", data.group.as_deref());
    insert_opt_str(&mut out, "arrowType", data.arrow_type.as_deref());
    copy_if_present(&mut out, element, "name");
    copy_if_present(&mut out, element, "strokeColor");
    copy_if_present(&mut out, element, "backgroundColor");

    if let Some(style) = element.get("strokeStyle").and_then(Value::as_str) {
        if style != "solid" {
            out.insert("strokeStyle".to_owned(), json!(style));
        }
    }

    if let Some(fill) = element.get("fillStyle").and_then(Value::as_str) {
        if fill != "solid" {
            out.insert("fillStyle".to_owned(), json!(fill));
        }
    }

    if let Some(rough) = element.get("roughness").and_then(Value::as_i64) {
        if rough != 1 {
            out.insert("roughness".to_owned(), json!(rough));
        }
    }

    if let Some(opacity) = element.get("opacity").and_then(Value::as_f64) {
        if opacity != 100.0 {
            out.insert("opacity".to_owned(), json!(opacity));
        }
    }

    if let Some(angle) = element.get("angle").and_then(Value::as_f64) {
        if angle != 0.0 {
            out.insert("angle".to_owned(), json!((angle * 180.0 / PI).round()));
        }
    }

    if is_text {
        copy_if_present(&mut out, element, "fontSize");

        if let Some(id) = element.get("fontFamily").and_then(Value::as_i64) {
            insert_opt_str(&mut out, "fontFamily", font_name(id));
        }
    }

    copy_if_non_null(&mut out, element, "startArrowhead");

    if let Some(end) = element.get("endArrowhead").filter(|v| !v.is_null()) {
        if !(el_type == "arrow" && end.as_str() == Some("arrow")) {
            out.insert("endArrowhead".to_owned(), end.clone());
        }
    }

    copy_if_non_null(&mut out, element, "frameId");

    if let Some(group_ids) = element.get("groupIds").and_then(Value::as_array) {
        if !group_ids.is_empty() {
            out.insert("groupIds".to_owned(), Value::Array(group_ids.clone()));
        }
    }

    if element.get("locked").and_then(Value::as_bool) == Some(true) {
        out.insert("locked".to_owned(), Value::Bool(true));
    }

    out
}

fn insert_opt_str(out: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(v) = value {
        out.insert(key.to_owned(), Value::String(v.to_owned()));
    }
}

fn copy_if_present(out: &mut Map<String, Value>, src: &Element, key: &str) {
    if let Some(v) = src.get(key) {
        out.insert(key.to_owned(), v.clone());
    }
}

fn copy_if_non_null(out: &mut Map<String, Value>, src: &Element, key: &str) {
    if let Some(v) = src.get(key).filter(|val| !val.is_null()) {
        out.insert(key.to_owned(), v.clone());
    }
}
