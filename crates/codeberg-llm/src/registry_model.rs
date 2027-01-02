//! Model-entry YAML parsing and validation for `ModelRegistry`.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use crate::error::LlmError;
use crate::pricing::parse_pricing;
use crate::registry_overrides::parse_overrides;
use crate::registry_types::{CatalogModel, ModelInput};
use crate::types::ReasoningEffort;

const MIN_CONTEXT_WINDOW: u64 = 1_024;

pub(crate) fn parse_catalog_model(
    provider: &str,
    id: &str,
    raw: &Value,
    base_dir: &Path,
) -> Result<CatalogModel, LlmError> {
    let key = format!("{provider}:{id}");
    let obj = raw
        .as_object()
        .ok_or_else(|| LlmError::Configuration(format!("invalid model in models.yml: {key}")))?;

    if id.trim().is_empty() || id.chars().any(char::is_whitespace) {
        return Err(LlmError::Configuration(format!(
            "invalid model in models.yml: {key}"
        )));
    }

    let wire_model = match obj.get("model") {
        None => id.to_owned(),
        Some(Value::String(s)) if !s.trim().is_empty() && !s.chars().any(char::is_whitespace) => {
            s.clone()
        }
        Some(_) => {
            return Err(LlmError::Configuration(format!(
                "invalid model name for {key}"
            )));
        }
    };

    let context_window = obj
        .get("context_window")
        .and_then(Value::as_u64)
        .filter(|&w| w >= MIN_CONTEXT_WINDOW)
        .ok_or_else(|| LlmError::Configuration(format!("invalid context_window for {key}")))?;

    let efforts = parse_efforts(obj.get("efforts"), provider, &key)?;
    let inputs = parse_inputs(obj.get("inputs"), &key)?;
    let pricing = parse_pricing(obj.get("pricing"), &key)?;
    let overrides = parse_overrides(obj, &key, base_dir)?;

    let label = match obj.get("label") {
        None => id.to_owned(),
        Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
        Some(_) => return Err(LlmError::Configuration(format!("invalid label for {key}"))),
    };

    Ok(CatalogModel {
        key,
        model: format!("{provider}:{wire_model}"),
        wire_model,
        provider: provider.to_owned(),
        label,
        context_window,
        efforts,
        inputs,
        pricing,
        overrides,
    })
}

fn parse_efforts(
    raw: Option<&Value>,
    provider: &str,
    key: &str,
) -> Result<Vec<ReasoningEffort>, LlmError> {
    let arr = raw
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| LlmError::Configuration(format!("invalid efforts for {key}")))?;

    let mut out = Vec::new();

    for item in arr {
        let effort = match item.as_str() {
            Some("provider-default") => ReasoningEffort::ProviderDefault,
            Some("none") => ReasoningEffort::None,
            Some("minimal") => ReasoningEffort::Minimal,
            Some("low") => ReasoningEffort::Low,
            Some("medium") => ReasoningEffort::Medium,
            Some("high") => ReasoningEffort::High,
            Some("xhigh") => ReasoningEffort::XHigh,
            Some("max") => {
                if provider != "openai" && provider != "thinktank" {
                    return Err(LlmError::Configuration(
                        "max effort requires an OpenAI Responses provider (openai or thinktank)"
                            .to_owned(),
                    ));
                }
                ReasoningEffort::Max
            }
            _ => {
                return Err(LlmError::Configuration(format!(
                    "invalid efforts for {key}"
                )));
            }
        };

        if !out.contains(&effort) {
            out.push(effort);
        }
    }

    Ok(out)
}

fn parse_inputs(raw: Option<&Value>, key: &str) -> Result<Vec<ModelInput>, LlmError> {
    let Some(value) = raw else {
        return Ok(vec![ModelInput::Text]);
    };

    let arr = value
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| LlmError::Configuration(format!("invalid inputs for {key}")))?;

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    for item in arr {
        let input = match item.as_str() {
            Some("text") => ModelInput::Text,
            Some("vision") => ModelInput::Vision,
            Some("audio") => ModelInput::Audio,
            Some("video") => ModelInput::Video,
            Some("pdf") => ModelInput::Pdf,
            _ => return Err(LlmError::Configuration(format!("invalid inputs for {key}"))),
        };

        if seen.insert(item.as_str().unwrap_or_default().to_owned()) {
            out.push(input);
        }
    }

    if !out.contains(&ModelInput::Text) {
        return Err(LlmError::Configuration(format!("invalid inputs for {key}")));
    }

    Ok(out)
}
