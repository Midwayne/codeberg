//! Read saved themes and theme preferences cleanly while keeping LLM theme generation
//! explicitly separated on the on-demand worker boundary.

mod request;

use super::io::{open_dir_nofollow, read_json_in, DEFAULT_JSON_LIMIT};
use super::io_write::write_bytes_atomic;
use super::{LocalViewError, LocalViewResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

pub use request::{
    validate_generate_request, ThemeGenerateRequest, MAX_THEME_BASE_CHARS, MAX_THEME_PROMPT_CHARS,
};

pub const THEME_GENERATE_PATH: &str = "/api/themes/generate";
pub const DEFAULT_THEME_ID: &str = "graphite";
pub const MAX_CUSTOM_THEMES: usize = 12;

const THEMES_FILE: &str = "themes.json";

const BUILTIN_THEME_IDS: [&str; 14] = [
    "graphite",
    "porcelain",
    "midnight",
    "aurora",
    "snowfall",
    "fireflies",
    "rainfall",
    "lanterns",
    "parchment",
    "ember",
    "phosphor",
    "watercolor",
    "koi-pond",
    "neon-horizon",
];

/// Explicit routing marker ensuring theme generation always delegates to the on-demand worker.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeRouteTarget {
    OnDemandWorker,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedCustomTheme {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    pub palette: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeState {
    pub active_theme_id: String,
    pub custom_themes: Vec<SavedCustomTheme>,
    pub builtin_themes: Vec<&'static str>,
    pub max_custom_themes: usize,
    pub generate_path: &'static str,
    pub generation_target: ThemeRouteTarget,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredThemeDocument {
    active_theme_id: Option<String>,
    #[serde(default)]
    custom_themes: Vec<Value>,
}

/// Read saved custom themes and resolved active theme preference from `<home>/themes.json`.
pub fn read_theme_state(home: &Path) -> LocalViewResult<ThemeState> {
    let stored = read_stored_document(home)?;
    let custom_themes = stored
        .as_ref()
        .map(|doc| restore_custom_themes(&doc.custom_themes))
        .unwrap_or_default();

    let requested = stored
        .as_ref()
        .and_then(|doc| doc.active_theme_id.as_deref());
    let active_theme_id = resolve_active_theme_id(requested, &custom_themes);

    Ok(ThemeState {
        active_theme_id,
        custom_themes,
        builtin_themes: BUILTIN_THEME_IDS.to_vec(),
        max_custom_themes: MAX_CUSTOM_THEMES,
        generate_path: THEME_GENERATE_PATH,
        generation_target: ThemeRouteTarget::OnDemandWorker,
    })
}

/// Atomically persist theme preferences and custom themes into `<home>/themes.json`.
pub fn save_theme_state(home: &Path, state: &ThemeState) -> LocalViewResult<ThemeState> {
    if state.custom_themes.len() > MAX_CUSTOM_THEMES {
        return Err(LocalViewError::bad_request(format!(
            "You have {MAX_CUSTOM_THEMES} themes. Delete one to create another."
        )));
    }

    for theme in &state.custom_themes {
        if !is_custom_theme_id(&theme.id) {
            return Err(LocalViewError::bad_request("Invalid custom theme id."));
        }
    }

    let active_theme_id =
        resolve_active_theme_id(Some(&state.active_theme_id), &state.custom_themes);
    let payload = serde_json::json!({
        "activeThemeId": active_theme_id,
        "customThemes": state.custom_themes,
    });
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|error| LocalViewError::unavailable(error.to_string()))?;

    write_bytes_atomic(home, THEMES_FILE, &bytes)
        .map_err(|error| LocalViewError::unavailable(format!("Cannot save themes: {error}")))?;

    read_theme_state(home)
}

fn read_stored_document(home: &Path) -> LocalViewResult<Option<StoredThemeDocument>> {
    let dir = match open_dir_nofollow(home) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(LocalViewError::unavailable(format!(
                "Cannot read themes directory: {error}"
            )));
        }
    };

    read_json_in(&dir, THEMES_FILE, DEFAULT_JSON_LIMIT)
}

fn restore_custom_themes(entries: &[Value]) -> Vec<SavedCustomTheme> {
    let mut restored = Vec::new();
    for entry in entries {
        if restored.len() >= MAX_CUSTOM_THEMES {
            break;
        }

        let Ok(theme) = serde_json::from_value::<SavedCustomTheme>(entry.clone()) else {
            continue;
        };

        if is_custom_theme_id(&theme.id) {
            restored.push(theme);
        }
    }

    restored
}

fn resolve_active_theme_id(requested: Option<&str>, custom: &[SavedCustomTheme]) -> String {
    let Some(raw) = requested else {
        return DEFAULT_THEME_ID.to_owned();
    };

    let normalized = match raw {
        "dark" => "graphite",
        "light" => "porcelain",
        other => other,
    };

    if BUILTIN_THEME_IDS.contains(&normalized) || custom.iter().any(|item| item.id == normalized) {
        normalized.to_owned()
    } else {
        DEFAULT_THEME_ID.to_owned()
    }
}

fn is_custom_theme_id(id: &str) -> bool {
    let Some(suffix) = id.strip_prefix("custom-") else {
        return false;
    };

    !suffix.is_empty()
        && suffix.len() <= 64
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}
