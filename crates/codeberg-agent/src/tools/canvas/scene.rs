//! Scene-wide appearance settings (`background`, `grid`, `roughness`, `fontFamily`, `roundness`).

use super::elements::bump;
use super::error::{CanvasError, CanvasResult};
use super::groups::is_deleted;
use super::styles::{font_id, roundness_for};
use super::types::{Scene, SceneInput};
use serde_json::{json, Value};

/// Update `scene.appState` defaults and optionally restyle live elements to match.
pub fn configure_scene(scene: &mut Scene, input: &SceneInput) -> CanvasResult<()> {
    let mut changed = false;

    if let Some(bg) = &input.background {
        scene
            .app_state
            .insert("viewBackgroundColor".to_owned(), json!(bg));
        changed = true;
    }

    if let Some(grid) = input.grid {
        scene
            .app_state
            .insert("gridModeEnabled".to_owned(), json!(grid));
        changed = true;
    }

    if let Some(size) = input.grid_size {
        scene.app_state.insert("gridSize".to_owned(), json!(size));
        changed = true;
    }

    if let Some(roughness) = input.roughness {
        scene
            .app_state
            .insert("currentItemRoughness".to_owned(), json!(roughness));
        changed = true;
    }

    let font = font_id(input.font_family.as_deref())?;

    if let Some(id) = font {
        scene
            .app_state
            .insert("currentItemFontFamily".to_owned(), json!(id));
        changed = true;
    }

    if let Some(roundness) = &input.roundness {
        scene
            .app_state
            .insert("currentItemRoundness".to_owned(), json!(roundness));
        changed = true;
    }

    if !changed {
        return Err(CanvasError::InvalidRequest(
            "scene needs at least one setting.".to_owned(),
        ));
    }

    if input.restyle != Some(false) {
        restyle_all(scene, input, font);
    }

    Ok(())
}

fn restyle_all(scene: &mut Scene, input: &SceneInput, font: Option<i64>) {
    for element in &mut scene.elements {
        if is_deleted(element) {
            continue;
        }

        let before = (
            element.get("roughness").cloned(),
            element.get("fontFamily").cloned(),
            element.get("roundness").cloned(),
        );
        let el_type = element
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        if let Some(roughness) = input.roughness {
            if el_type != "freedraw" {
                element.insert("roughness".to_owned(), json!(roughness));
            }
        }

        if let Some(id) = font {
            if el_type == "text" {
                element.insert("fontFamily".to_owned(), json!(id));
            }
        }

        if let Some(roundness) = &input.roundness {
            if el_type != "arrow" {
                element.insert("roundness".to_owned(), roundness_for(&el_type, roundness));
            }
        }

        let after = (
            element.get("roughness").cloned(),
            element.get("fontFamily").cloned(),
            element.get("roundness").cloned(),
        );

        if after != before {
            bump(element);
        }
    }
}
