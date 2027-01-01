//! Standalone model catalog loading unified onto `codeberg_llm::ModelRegistry`.

use std::env;
use std::path::Path;

use codeberg_d::ModelCatalog;
use codeberg_llm::{CatalogModel, DecisionModelEntry, ModelRegistry, ProviderEntry};
use serde_json::{json, Map, Value};

use super::config::StandaloneEnv;

#[derive(Debug)]
pub(crate) enum CatalogError {
    NoAvailableProviders { missing: Vec<Value> },
    InvalidConfig(String),
}

pub(crate) struct LoadedCatalog {
    pub catalog: ModelCatalog,
    pub models: Vec<Value>,
    pub decision_models: Vec<Value>,
}

pub(crate) fn load_catalog(
    home: &Path,
    env_cfg: &StandaloneEnv,
) -> Result<LoadedCatalog, CatalogError> {
    if env_cfg.demo_mode {
        return build_demo_catalog();
    }

    let models_path = home.join("models.yml");

    if models_path.is_file() {
        return load_from_registry(&models_path, env_cfg);
    }

    load_fallback_catalog(env_cfg)
}

pub(crate) fn has_env(name: &str) -> bool {
    env::var(name)
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
}

pub(crate) fn provider_label(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" | "gemini" => "Google",
        "openrouter" => "OpenRouter",
        "cloudflare" => "Cloudflare",
        "typesafe" => "TypeSafe",
        other => other,
    }
}

fn load_from_registry(
    models_path: &Path,
    env_cfg: &StandaloneEnv,
) -> Result<LoadedCatalog, CatalogError> {
    let registry = ModelRegistry::from_file(models_path)
        .map_err(|err| CatalogError::InvalidConfig(err.to_string()))?;

    let models: Vec<Value> = registry
        .available_models(has_env)
        .into_iter()
        .map(catalog_model_to_json)
        .collect();

    if models.is_empty() {
        let missing = missing_from_registry(&registry);
        return Err(CatalogError::NoAvailableProviders { missing });
    }

    let decision_models: Vec<Value> = registry
        .available_decision_models(has_env)
        .into_iter()
        .map(decision_model_to_json)
        .collect();

    let default_decision = registry
        .default_decision()
        .filter(|key| decision_models.iter().any(|entry| entry["key"] == *key))
        .map(str::to_owned);

    assemble_loaded(
        models,
        decision_models,
        default_decision,
        env_cfg.default_model.as_deref(),
    )
}

fn load_fallback_catalog(env_cfg: &StandaloneEnv) -> Result<LoadedCatalog, CatalogError> {
    let Some(spec) = env_cfg.default_model.as_deref() else {
        return Err(CatalogError::NoAvailableProviders {
            missing: Vec::new(),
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

    if !provider_is_available(provider) {
        let missing = missing_builtin_entry(provider).into_iter().collect();
        return Err(CatalogError::NoAvailableProviders { missing });
    }

    let entry = json!({
        "key": spec,
        "model": spec,
        "provider": provider,
        "label": model_id,
        "contextWindow": 128_000,
        "efforts": ["provider-default"],
        "inputs": ["text"],
    });

    assemble_loaded(vec![entry], Vec::new(), None, Some(spec))
}

fn build_demo_catalog() -> Result<LoadedCatalog, CatalogError> {
    let entry = json!({
        "key": "demo:agent",
        "model": "demo:agent",
        "provider": "demo",
        "label": "agent",
        "contextWindow": 128_000,
        "efforts": ["provider-default"],
        "inputs": ["text"],
    });

    assemble_loaded(vec![entry], Vec::new(), None, Some("demo:agent"))
}

fn assemble_loaded(
    models: Vec<Value>,
    decision_models: Vec<Value>,
    default_decision: Option<String>,
    preferred: Option<&str>,
) -> Result<LoadedCatalog, CatalogError> {
    let default_chat = default_selection(&models, preferred);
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

fn catalog_model_to_json(entry: &CatalogModel) -> Value {
    let mut obj = Map::new();
    obj.insert("key".to_owned(), json!(entry.key));
    obj.insert("model".to_owned(), json!(entry.model));
    obj.insert("provider".to_owned(), json!(entry.provider));
    obj.insert("label".to_owned(), json!(entry.label));
    obj.insert("contextWindow".to_owned(), json!(entry.context_window));
    obj.insert(
        "efforts".to_owned(),
        serde_json::to_value(&entry.efforts).unwrap_or_else(|_| json!(["provider-default"])),
    );
    obj.insert(
        "inputs".to_owned(),
        serde_json::to_value(&entry.inputs).unwrap_or_else(|_| json!(["text"])),
    );

    if let Some(pricing) = &entry.pricing {
        if let Ok(val) = serde_json::to_value(pricing) {
            obj.insert("pricing".to_owned(), val);
        }
    }

    if let Some(overrides) = &entry.overrides {
        if let Ok(val) = serde_json::to_value(overrides) {
            obj.insert("overrides".to_owned(), val);
        }
    }

    Value::Object(obj)
}

fn decision_model_to_json(entry: &DecisionModelEntry) -> Value {
    json!({
        "key": entry.key,
        "model": format!("{}:{}", entry.provider, entry.model),
        "provider": entry.provider,
        "label": entry.label,
    })
}

fn missing_from_registry(registry: &ModelRegistry) -> Vec<Value> {
    registry
        .providers()
        .filter_map(missing_provider_entry)
        .collect()
}

fn missing_provider_entry(provider: &ProviderEntry) -> Option<Value> {
    if let Some(env_name) = provider.api_key_env.as_deref() {
        return (!has_env(env_name)).then(|| {
            json!({
                "provider": provider.name,
                "label": provider_label(&provider.name),
                "missing": [env_name],
            })
        });
    }

    let has_auth_header = provider.headers.keys().any(|key| {
        key.eq_ignore_ascii_case("authorization")
            || key.eq_ignore_ascii_case("x-api-key")
            || key.eq_ignore_ascii_case("api-key")
    });

    if has_auth_header {
        return None;
    }

    missing_builtin_entry(&provider.name)
}

fn missing_builtin_entry(provider: &str) -> Option<Value> {
    let missing: Vec<&'static str> = match provider {
        "openai" if !has_env("OPENAI_API_KEY") => vec!["OPENAI_API_KEY"],
        "anthropic" if !has_env("ANTHROPIC_API_KEY") => vec!["ANTHROPIC_API_KEY"],
        "google" | "gemini"
            if !has_env("GOOGLE_GENERATIVE_AI_API_KEY") && !has_env("GEMINI_API_KEY") =>
        {
            vec!["GOOGLE_GENERATIVE_AI_API_KEY"]
        }
        "openrouter" if !has_env("OPENROUTER_API_KEY") => vec!["OPENROUTER_API_KEY"],
        "cloudflare" if !has_env("CLOUDFLARE_API_TOKEN") && !has_env("CLOUDFLARE_API_KEY") => {
            vec!["CLOUDFLARE_API_TOKEN"]
        }
        "typesafe" if !has_env("TYPESAFE_API_KEY") => vec!["TYPESAFE_API_KEY"],
        _ => return None,
    };

    Some(json!({
        "provider": provider,
        "label": provider_label(provider),
        "missing": missing,
    }))
}

fn provider_is_available(provider: &str) -> bool {
    match provider {
        "openai" => has_env("OPENAI_API_KEY"),
        "anthropic" => has_env("ANTHROPIC_API_KEY"),
        "google" | "gemini" => has_env("GOOGLE_GENERATIVE_AI_API_KEY") || has_env("GEMINI_API_KEY"),
        "openrouter" => has_env("OPENROUTER_API_KEY"),
        "cloudflare" => has_env("CLOUDFLARE_API_TOKEN") || has_env("CLOUDFLARE_API_KEY"),
        "typesafe" => has_env("TYPESAFE_API_KEY"),
        "demo" => true,
        _ => true,
    }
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
