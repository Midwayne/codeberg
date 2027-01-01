//! Top-level canvas mutation dispatcher matching `agent/src/core/canvas/mutations.ts`.

use super::connections::reconnect;
use super::elements::{bump, make_element};
use super::error::{CanvasError, CanvasResult};
use super::groups::{
    bounds, elem_id, fit_groups, has_container, insertion_index, is_boundary, is_deleted, is_linear,
};
use super::labels::set_label;
use super::layout::layout;
use super::media::{attach_svg, prune_files};
use super::scene::configure_scene;
use super::styles::{scene_defaults, text_style};
use super::types::{Element, ElementInput, Mutation, Scene, SceneInput};
use super::update::update;
use serde_json::Value;
use std::collections::HashSet;

/// Apply one canvas operation (`add`, `update`, `delete`, `clear`, `layout`, `scene`).
pub fn mutate(scene: &mut Scene, operation: &str, input: &Mutation) -> CanvasResult<()> {
    match operation {
        "add" => add(scene, input)?,
        "update" => update(scene, input)?,
        "delete" => remove(scene, input.ids.as_deref().unwrap_or(&[])),
        "clear" => scene.elements.clear(),
        "layout" => {
            reconnect(&mut scene.elements)?;
            layout(&mut scene.elements, input.mode.as_deref().unwrap_or("flow"))?;
        }
        "scene" => {
            let defaults = SceneInput::default();
            configure_scene(scene, input.scene.as_ref().unwrap_or(&defaults))?;
        }
        _ => {
            return Err(CanvasError::InvalidRequest(
                "Unknown canvas operation.".to_owned(),
            ));
        }
    }

    if operation != "layout" {
        fit_groups(&mut scene.elements, false);
    }

    reconnect(&mut scene.elements)?;

    if matches!(operation, "delete" | "clear") {
        prune_files(scene);
    }

    Ok(())
}

fn add(scene: &mut Scene, input: &Mutation) -> CanvasResult<()> {
    let Some(items) = input.elements.as_deref().filter(|list| !list.is_empty()) else {
        return Err(CanvasError::InvalidRequest(
            "elements are required.".to_owned(),
        ));
    };

    let defaults = scene_defaults(&scene.app_state);
    let mut labels: Vec<(String, String, Element)> = Vec::new();
    let mut next_x = right_edge(&scene.elements);

    for item in items {
        let positioned = ElementInput {
            x: item.x.or(Some(next_x)),
            ..item.clone()
        };

        let mut element = make_element(&positioned, 0, defaults)?;
        let id = elem_id(&element).to_owned();

        if scene
            .elements
            .iter()
            .any(|existing| elem_id(existing) == id)
        {
            return Err(CanvasError::InvalidRequest(format!(
                "Element already exists: {id}"
            )));
        }

        let el_type = element
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        if el_type == "image" {
            attach_svg(scene, &mut element, item)?;
        }

        let (_, _, w, _) = bounds(&element);
        let ex = element.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let advance = !is_linear(&element) && !is_boundary(&element) && item.x.is_none();

        let index = insertion_index(&scene.elements, &element);
        scene.elements.insert(index, element);

        if advance {
            next_x = ex + w + 80.0;
        }

        if let Some(text) = &item.text {
            if !matches!(el_type.as_str(), "text" | "image" | "freedraw") {
                labels.push((id, text.clone(), text_style(item)?));
            }
        }
    }

    for (owner_id, text, style) in labels {
        set_label(
            &mut scene.elements,
            &owner_id,
            Some(&text),
            &style,
            defaults,
        )?;
    }

    Ok(())
}

fn right_edge(elements: &[Element]) -> f64 {
    elements
        .iter()
        .filter(|el| !is_deleted(el) && !has_container(el) && !is_linear(el))
        .map(|el| {
            let (x, _, w, _) = bounds(el);
            x + w
        })
        .fold(None::<f64>, |acc, right| {
            Some(acc.map_or(right, |cur| cur.max(right)))
        })
        .map_or(100.0, |max_right| max_right + 80.0)
}

fn remove(scene: &mut Scene, ids: &[String]) {
    let mut removed: HashSet<String> = ids.iter().cloned().collect();

    for element in &scene.elements {
        let start = element
            .get("startBinding")
            .and_then(Value::as_object)
            .and_then(|b| b.get("elementId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let end = element
            .get("endBinding")
            .and_then(Value::as_object)
            .and_then(|b| b.get("elementId"))
            .and_then(Value::as_str)
            .unwrap_or("");

        if removed.contains(start) || removed.contains(end) {
            removed.insert(elem_id(element).to_owned());
        }
    }

    for element in &mut scene.elements {
        let container = element
            .get("containerId")
            .and_then(Value::as_str)
            .unwrap_or("");

        if removed.contains(elem_id(element))
            || (!container.is_empty() && removed.contains(container))
        {
            element.insert("isDeleted".to_owned(), Value::Bool(true));
            bump(element);
        }

        if let Some(frame_id) = element.get("frameId").and_then(Value::as_str) {
            if removed.contains(frame_id) {
                element.insert("frameId".to_owned(), Value::Null);
            }
        }
    }
}
