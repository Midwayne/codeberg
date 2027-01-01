//! Metadata (`/api/meta`) and usage accounting (`/api/settings/usage`) services.

mod usage;

use super::io::{read_json_bounded, DEFAULT_JSON_LIMIT};
use super::learning::read_learning_settings;
use super::LocalViewResult;
use crate::ModelCatalog;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;

pub use usage::{resolve_usage_csv, resolve_usage_report, UsageQuery};

/// Inputs for resolving `GET /api/meta` without starting a Node process.
pub struct MetaRequest<'a> {
    pub fallback_title: String,
    pub codeberg_home: PathBuf,
    pub learning_root: Option<PathBuf>,
    pub catalog: Option<&'a ModelCatalog>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MetaCapabilities {
    pub learning: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MetaResponse {
    pub title: String,
    pub capabilities: MetaCapabilities,
}

/// Format the browser title shared by `/api/meta` and fallback pages (`formatWebTitle`).
pub fn format_web_title(model_spec: &str, reasoning: Option<&str>) -> String {
    let model_name = parse_model_id(model_spec).unwrap_or(model_spec);
    let effort = reasoning.unwrap_or("provider-default");

    format!("{model_name} · reasoning: {effort}")
}

/// Resolve `/api/meta` (`title` and `capabilities.learning`), usable even before setup completes.
pub fn resolve_meta(request: &MetaRequest<'_>) -> LocalViewResult<MetaResponse> {
    let learning = if crate::settings::not_disabled("CODEBERG_LEARNING_USE") {
        match &request.learning_root {
            Some(root) => {
                let settings = read_learning_settings(root)?.settings;
                settings.enabled && settings.history && settings.history_capture
            }
            None => false,
        }
    } else {
        false
    };

    let title = resolve_default_title(request)?.unwrap_or_else(|| request.fallback_title.clone());

    Ok(MetaResponse {
        title,
        capabilities: MetaCapabilities { learning },
    })
}

fn resolve_default_title(request: &MetaRequest<'_>) -> LocalViewResult<Option<String>> {
    let Some(catalog) = request.catalog else {
        return Ok(None);
    };

    let saved: Value = read_json_bounded(
        &request.codeberg_home.join("model-settings.json"),
        DEFAULT_JSON_LIMIT,
    )?
    .unwrap_or(Value::Null);

    let resolved = catalog.resolve(&saved);
    let Some(chat_key) = resolved.pointer("/chat/key").and_then(Value::as_str) else {
        return Ok(None);
    };
    let effort = resolved.pointer("/chat/effort").and_then(Value::as_str);

    let selected = resolved
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| {
            models
                .iter()
                .find(|entry| entry.get("key").and_then(Value::as_str) == Some(chat_key))
        });

    let Some(selected) = selected else {
        return Ok(None);
    };

    let model = selected
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or(chat_key);
    let key = selected
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or(chat_key);
    let provider = selected
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("");

    let suffix = if key != model {
        let alias = key
            .strip_prefix(provider)
            .and_then(|rest| rest.strip_prefix(':'))
            .unwrap_or(key);
        format!(" · {alias}")
    } else {
        String::new()
    };

    Ok(Some(format!(
        "Default: {}{}",
        format_web_title(model, effort),
        suffix
    )))
}

fn parse_model_id(spec: &str) -> Option<&str> {
    let (provider, model_id) = spec.split_once(':')?;
    if provider.trim().is_empty() || model_id.trim().is_empty() {
        return None;
    }

    Some(model_id)
}
