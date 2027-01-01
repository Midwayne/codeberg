//! Compact scene description and summary serialization for `CanvasStore`.

use super::describe::style_summary;
use super::groups::{bounds, elem_id, has_container, is_deleted};
use super::issues::find_issues;
use super::types::{Element, Scene};
use super::validation::portable_app_state;
use serde_json::{json, Map, Value};
use std::path::Path;

pub(super) fn build_summary(root: &Path, url: &str, chat_id: Option<&str>, scene: &Scene) -> Value {
    let count = scene.elements.iter().filter(|el| !is_deleted(el)).count();
    let path = root.join(format!("{}.excalidraw", scene.name));
    let mut map = Map::new();

    if let Some(id) = chat_id {
        map.insert("kind".to_owned(), json!("canvas"));
        map.insert("chatId".to_owned(), json!(id));
    } else {
        map.insert("name".to_owned(), json!(scene.name));
    }

    map.insert("revision".to_owned(), json!(scene.revision));
    map.insert("updatedAt".to_owned(), json!(scene.updated_at));
    map.insert("path".to_owned(), json!(path.to_string_lossy()));
    map.insert("url".to_owned(), json!(url));
    map.insert("elementCount".to_owned(), json!(count));

    Value::Object(map)
}

pub(super) fn build_description(
    root: &Path,
    url: &str,
    chat_id: Option<&str>,
    scene: &Scene,
    offset: usize,
    limit: usize,
) -> Value {
    let live: Vec<&Element> = scene.elements.iter().filter(|el| !is_deleted(el)).collect();
    let entities: Vec<&Element> = live
        .iter()
        .copied()
        .filter(|el| !has_container(el))
        .collect();

    let elements: Vec<Value> = entities
        .iter()
        .skip(offset)
        .take(limit)
        .map(|el| entity_entry(el, &live))
        .collect();

    let mut summary = build_summary(root, url, chat_id, scene);

    if let Some(map) = summary.as_object_mut() {
        map.insert(
            "scene".to_owned(),
            Value::Object(portable_app_state(&scene.app_state)),
        );
        map.insert("total".to_owned(), json!(entities.len()));
        map.insert("elements".to_owned(), Value::Array(elements));
        map.insert("issues".to_owned(), json!(find_issues(&scene.elements)));
    }

    summary
}

fn entity_entry(el: &Element, live: &[&Element]) -> Value {
    let (x, y, width, height) = bounds(el);
    let mut entry = style_summary(el);

    entry.insert("id".to_owned(), json!(elem_id(el)));
    entry.insert(
        "type".to_owned(),
        el.get("type").cloned().unwrap_or(Value::Null),
    );
    entry.insert("x".to_owned(), json!(x));
    entry.insert("y".to_owned(), json!(y));
    entry.insert("width".to_owned(), json!(width));
    entry.insert("height".to_owned(), json!(height));

    let label_text = el.get("text").and_then(Value::as_str).or_else(|| {
        live.iter()
            .find(|l| l.get("containerId").and_then(Value::as_str) == Some(elem_id(el)))
            .and_then(|l| l.get("text"))
            .and_then(Value::as_str)
    });

    if let Some(t) = label_text {
        let clipped: String = t.chars().take(2000).collect();
        entry.insert("text".to_owned(), Value::String(clipped));
    }

    if let Some(from) = el
        .get("startBinding")
        .and_then(Value::as_object)
        .and_then(|b| b.get("elementId"))
    {
        entry.insert("from".to_owned(), from.clone());
    }

    if let Some(to) = el
        .get("endBinding")
        .and_then(Value::as_object)
        .and_then(|b| b.get("elementId"))
    {
        entry.insert("to".to_owned(), to.clone());
    }

    Value::Object(entry)
}
