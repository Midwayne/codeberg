//! Standalone model catalog loading, provider filtering, and missing-credential helpers.
use super::config::{ProviderPresence, StandaloneEnv};
use super::yaml_parser::parse_models_yaml;
use codeberg_d::settings_file::read;
use codeberg_d::ModelCatalog;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug)]
pub(crate) enum CatalogError {
    NoAvailableProviders { providers: Vec<String> },
    InvalidConfig(String),
}

pub(crate) struct LoadedCatalog {
    pub catalog: ModelCatalog,
    pub models: Vec<Value>,
    pub decision_models: Vec<Value>,
}

pub(crate) fn load_catalog(
    home: &Path,
    env: &StandaloneEnv,
) -> Result<LoadedCatalog, CatalogError> {
    let raw = read(&home.join("models.yml"))
        .map_err(|err| CatalogError::InvalidConfig(format!("Cannot read models.yml: {err}")))?;

    let (all_models, all_decisions) = match raw {
        Some(bytes) => parse_models_yaml(&bytes)?,
        None => fallback_models(env)?,
    };

    let mut provider_names = BTreeSet::new();
    for entry in &all_models {
        if let Some(provider) = entry["provider"].as_str() {
            provider_names.insert(provider.to_owned());
        }
    }

    let models: Vec<Value> = all_models
        .into_iter()
        .filter(|entry| {
            entry["provider"]
                .as_str()
                .is_some_and(|p| env.providers.is_available(p))
        })
        .collect();

    if models.is_empty() {
        return Err(CatalogError::NoAvailableProviders {
            providers: provider_names.into_iter().collect(),
        });
    }

    let decision_models: Vec<Value> = all_decisions
        .into_iter()
        .filter(|entry| {
            entry["provider"]
                .as_str()
                .is_some_and(|p| env.providers.is_available(p))
        })
        .collect();

    let default_chat = default_selection(&models, env.default_model.as_deref());
    let default_decision = decision_models
        .first()
        .and_then(|entry| entry["key"].as_str())
        .map(str::to_owned);

    let catalog_json = json!({
        "models": models,
        "decisionModels": decision_models,
        "decisions": default_decision,
        "chat": default_chat,
        "learning": default_chat,
    });

    let catalog: ModelCatalog = serde_json::from_value(catalog_json)
        .map_err(|err| CatalogError::InvalidConfig(err.to_string()))?;

    Ok(LoadedCatalog {
        catalog,
        models,
        decision_models,
    })
}

pub(crate) fn provider_label(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" => "Google",
        "openrouter" => "OpenRouter",
        "cloudflare" => "Cloudflare",
        "typesafe" => "TypeSafe",
        other => other,
    }
}

pub(crate) fn missing_provider_entries(
    providers: &[String],
    presence: ProviderPresence,
) -> Vec<Value> {
    providers
        .iter()
        .filter_map(|provider| {
            let missing = presence.missing_env(provider);
            if missing.is_empty() {
                None
            } else {
                Some(json!({
                    "provider": provider,
                    "label": provider_label(provider),
                    "missing": missing,
                }))
            }
        })
        .collect()
}

fn default_selection(models: &[Value], preferred: Option<&str>) -> Value {
    if let Some(spec) = preferred {
        if let Some(entry) = models
            .iter()
            .find(|item| item["key"] == spec || item["model"] == spec)
        {
            let effort = entry["efforts"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .unwrap_or("provider-default");

            return json!({ "key": entry["key"], "effort": effort });
        }
    }

    let first = &models[0];
    let effort = first["efforts"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("provider-default");

    json!({ "key": first["key"], "effort": effort })
}

fn fallback_models(env: &StandaloneEnv) -> Result<(Vec<Value>, Vec<Value>), CatalogError> {
    let spec = if env.demo_mode {
        "demo:agent".to_owned()
    } else if let Some(model) = &env.default_model {
        model.clone()
    } else {
        return Err(CatalogError::NoAvailableProviders {
            providers: Vec::new(),
        });
    };

    let Some((provider, model_id)) = spec.split_once(':') else {
        return Err(CatalogError::InvalidConfig(format!(
            "Invalid CODEBERG_MODEL format: {spec}"
        )));
    };

    if provider.is_empty() || model_id.is_empty() {
        return Err(CatalogError::InvalidConfig(format!(
            "Invalid CODEBERG_MODEL format: {spec}"
        )));
    }

    let entry = json!({
        "key": spec,
        "model": spec,
        "provider": provider,
        "label": model_id,
        "contextWindow": 128000,
        "efforts": ["provider-default"],
        "inputs": ["text"],
    });

    Ok((vec![entry], Vec::new()))
}
