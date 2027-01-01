//! Style constants, font mappings, roundness, and scene-wide defaults.

use super::error::{CanvasError, CanvasResult};
use serde_json::{json, Map, Value};

pub use super::styles_convert::{shape_style, text_style};

pub const FONT_NAMES: [&str; 8] = [
    "excalifont",
    "nunito",
    "comic-shanns",
    "lilita-one",
    "virgil",
    "helvetica",
    "cascadia",
    "liberation-sans",
];

pub const ARROWHEADS: [&str; 12] = [
    "arrow",
    "bar",
    "dot",
    "circle",
    "circle_outline",
    "triangle",
    "triangle_outline",
    "diamond",
    "diamond_outline",
    "crowfoot_one",
    "crowfoot_many",
    "crowfoot_one_or_many",
];

pub const ARROW_TYPES: [&str; 3] = ["straight", "curved", "elbow"];

/// Scene-wide defaults for new elements, persisted in Excalidraw `appState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneDefaults {
    pub roughness: i64,
    pub font_family: i64,
    pub roundness: &'static str,
}

impl Default for SceneDefaults {
    fn default() -> Self {
        Self {
            roughness: 1,
            font_family: 5,
            roundness: "round",
        }
    }
}

/// Extract `SceneDefaults` from a scene's `appState` map.
pub fn scene_defaults(app_state: &Map<String, Value>) -> SceneDefaults {
    let roughness = app_state
        .get("currentItemRoughness")
        .and_then(Value::as_i64)
        .unwrap_or(1);

    let font_family = app_state
        .get("currentItemFontFamily")
        .and_then(Value::as_i64)
        .unwrap_or(5);

    let roundness = match app_state
        .get("currentItemRoundness")
        .and_then(Value::as_str)
    {
        Some("sharp") => "sharp",
        _ => "round",
    };

    SceneDefaults {
        roughness,
        font_family,
        roundness,
    }
}

/// Map a readable font name to its Excalidraw numeric font family ID.
pub fn font_id(name: Option<&str>) -> CanvasResult<Option<i64>> {
    let Some(name) = name else {
        return Ok(None);
    };

    let id = match name {
        "excalifont" => 5,
        "nunito" => 6,
        "comic-shanns" => 8,
        "lilita-one" => 7,
        "virgil" => 1,
        "helvetica" => 2,
        "cascadia" => 3,
        "liberation-sans" => 9,
        _ => {
            return Err(CanvasError::InvalidRequest(format!(
                "Unknown font: {name}. Use one of {}.",
                FONT_NAMES.join(", ")
            )));
        }
    };

    Ok(Some(id))
}

/// Map an Excalidraw numeric font family ID back to its readable name.
pub fn font_name(id: i64) -> Option<&'static str> {
    match id {
        5 => Some("excalifont"),
        6 => Some("nunito"),
        8 => Some("comic-shanns"),
        7 => Some("lilita-one"),
        1 => Some("virgil"),
        2 => Some("helvetica"),
        3 => Some("cascadia"),
        9 => Some("liberation-sans"),
        _ => None,
    }
}

/// Convert `sharp`/`round` to Excalidraw's per-element `roundness` JSON value.
pub fn roundness_for(element_type: &str, roundness: &str) -> Value {
    if roundness == "sharp" {
        return Value::Null;
    }

    if matches!(element_type, "rectangle" | "image" | "frame") {
        return json!({ "type": 3 });
    }

    if matches!(element_type, "arrow" | "line") {
        return json!({ "type": 2 });
    }

    Value::Null
}
