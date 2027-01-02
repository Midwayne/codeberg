//! Scene, element, input, and mutation types matching `agent/src/core/canvas/types.ts`.

use super::error::{CanvasError, CanvasResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Lossless Excalidraw element representation preserving browser-owned properties.
pub type Element = Map<String, Value>;

/// Excalidraw v2 scene document compatible with `backend/src/local_views/canvas`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    #[serde(rename = "type")]
    pub kind: String,

    pub version: u32,
    pub source: String,
    pub name: String,
    pub elements: Vec<Element>,
    pub app_state: Map<String, Value>,
    pub files: Map<String, Value>,
    pub revision: u64,
    pub updated_at: String,
}

impl Scene {
    /// Construct a fresh empty Excalidraw v2 scene owned by Codeberg.
    pub fn empty(name: impl Into<String>, updated_at: impl Into<String>) -> Self {
        let mut app_state = Map::new();
        app_state.insert(
            "viewBackgroundColor".to_owned(),
            Value::String("#ffffff".to_owned()),
        );

        Self {
            kind: "excalidraw".to_owned(),
            version: 2,
            source: "codeberg".to_owned(),
            name: name.into(),
            elements: Vec::new(),
            app_state,
            files: Map::new(),
            revision: 0,
            updated_at: updated_at.into(),
        }
    }
}

/// Persisted `<root>/settings.json` toggle for a project's canvas store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasSettings {
    pub enabled: bool,
}

/// Codeberg metadata stored under `element.customData.codeberg`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodebergData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrow_type: Option<String>,
}

/// Caller input for creating or updating one canvas element.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ElementInput {
    pub id: Option<String>,

    #[serde(rename = "type")]
    pub kind: Option<String>,

    pub text: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub role: Option<String>,
    pub group: Option<String>,
    pub stroke_color: Option<String>,
    pub background_color: Option<String>,
    pub stroke_style: Option<String>,
    pub fill_style: Option<String>,
    pub stroke_width: Option<f64>,
    pub roughness: Option<i64>,
    pub opacity: Option<f64>,
    pub angle: Option<f64>,
    pub roundness: Option<String>,
    pub font_size: Option<f64>,
    pub font_family: Option<String>,
    pub text_align: Option<String>,
    pub vertical_align: Option<String>,

    #[serde(default, deserialize_with = "deserialize_nullable_opt_string")]
    pub start_arrowhead: Option<Option<String>>,

    #[serde(default, deserialize_with = "deserialize_nullable_opt_string")]
    pub end_arrowhead: Option<Option<String>>,

    pub arrow_type: Option<String>,
    pub points: Option<Vec<Vec<f64>>>,
    pub closed: Option<bool>,
    pub svg: Option<String>,
    pub group_ids: Option<Vec<String>>,
    pub locked: Option<bool>,
}

fn deserialize_nullable_opt_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

/// Scene-wide appearance defaults stored in Excalidraw `appState`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneInput {
    pub background: Option<String>,
    pub grid: Option<bool>,
    pub grid_size: Option<i64>,
    pub roughness: Option<i64>,
    pub font_family: Option<String>,
    pub roundness: Option<String>,
    pub restyle: Option<bool>,
}

/// Mutation payload passed to `CanvasStore::change`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mutation {
    pub name: Option<String>,
    pub revision: Option<u64>,
    pub elements: Option<Vec<ElementInput>>,
    pub ids: Option<Vec<String>>,
    pub mode: Option<String>,
    pub scene: Option<SceneInput>,
}

/// Validate a canvas filename stem (`1..=80` ASCII alphanumeric/`_`/`-`, excluding reserved names).
pub fn valid_canvas_name(name: &str) -> CanvasResult<()> {
    let bytes = name.as_bytes();
    let valid = (1..=80).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && !matches!(name, "index" | "settings");

    if !valid {
        return Err(CanvasError::InvalidRequest(
            "Invalid canvas name: use 1–80 letters, digits, hyphens or underscores.".to_owned(),
        ));
    }

    Ok(())
}

/// Match `backend/src/local_views/io.rs::is_valid_session_id`.
pub fn is_valid_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Validate that a segment is safe for single-component file paths.
pub fn validate_safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}
