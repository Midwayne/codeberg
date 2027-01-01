//! Decision-model YAML parsing and validation for `ModelRegistry`.

use serde_json::{Map, Value};
use url::Url;

use crate::error::LlmError;
use crate::registry_provider::is_valid_env_name;
use crate::registry_types::{DecisionApi, DecisionModelEntry};

pub(crate) fn parse_default_decision(
    decision_models: &[DecisionModelEntry],
    selected: Option<&Value>,
) -> Result<Option<String>, LlmError> {
    match selected {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(key)) if decision_models.iter().any(|d| d.key == *key) => {
            Ok(Some(key.clone()))
        }
        Some(_) => Err(LlmError::Configuration(
            "models.yml decisions must name a declared decision model or be null".to_owned(),
        )),
    }
}

pub(crate) fn parse_decision_models(
    provider: &str,
    def: &Map<String, Value>,
    raw_models: &Value,
) -> Result<Vec<DecisionModelEntry>, LlmError> {
    let Some(models_map) = raw_models.as_object() else {
        return Err(LlmError::Configuration(format!(
            "invalid decision_models provider: {provider}"
        )));
    };

    let (def_api, def_endpoint, def_key) = decision_defaults(provider);
    let api = resolve_decision_api(provider, def.get("decision_api"), def_api)?;

    let endpoint = def
        .get("decision_endpoint")
        .and_then(Value::as_str)
        .or(def_endpoint)
        .filter(|s| valid_decision_endpoint(s))
        .ok_or_else(|| {
            LlmError::Configuration(format!("invalid decision API configuration for {provider}"))
        })?
        .to_owned();

    let api_key_env = def
        .get("decision_api_key_env")
        .and_then(Value::as_str)
        .or(def_key)
        .filter(|s| is_valid_env_name(s))
        .ok_or_else(|| {
            LlmError::Configuration(format!("invalid decision API configuration for {provider}"))
        })?
        .to_owned();

    let mut out = Vec::with_capacity(models_map.len());

    for (id, raw) in models_map {
        let Some(obj) = raw.as_object() else {
            return Err(LlmError::Configuration(format!(
                "invalid decision model: {provider}:{id}"
            )));
        };

        let model = obj
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_owned();
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_owned();

        if id.trim().is_empty()
            || id.chars().any(char::is_whitespace)
            || model.trim().is_empty()
            || model.chars().any(char::is_whitespace)
            || label.trim().is_empty()
        {
            return Err(LlmError::Configuration(format!(
                "invalid decision model: {provider}:{id}"
            )));
        }

        out.push(DecisionModelEntry {
            key: format!("{provider}:{id}"),
            provider: provider.to_owned(),
            model,
            label,
            api,
            endpoint: endpoint.clone(),
            api_key_env: api_key_env.clone(),
        });
    }

    Ok(out)
}

fn decision_defaults(
    provider: &str,
) -> (
    Option<DecisionApi>,
    Option<&'static str>,
    Option<&'static str>,
) {
    match provider {
        "openai" => (
            Some(DecisionApi::OpenAi),
            Some("https://api.openai.com/v1/decisions"),
            Some("OPENAI_API_KEY"),
        ),
        "typesafe" => (
            Some(DecisionApi::SystemOne),
            Some("https://api.typesafe.ai/v1/systemone"),
            Some("TYPESAFE_API_KEY"),
        ),
        "openrouter" => (
            Some(DecisionApi::SystemOne),
            Some("https://openrouter.ai/api/alpha/decisions"),
            Some("OPENROUTER_API_KEY"),
        ),
        _ => (None, None, None),
    }
}

fn resolve_decision_api(
    provider: &str,
    raw: Option<&Value>,
    fallback: Option<DecisionApi>,
) -> Result<DecisionApi, LlmError> {
    match raw {
        Some(Value::String(s)) => match s.as_str() {
            "openai" => Ok(DecisionApi::OpenAi),
            "system-one" => Ok(DecisionApi::SystemOne),
            "cloudflare" => Ok(DecisionApi::Cloudflare),
            _ => Err(LlmError::Configuration(format!(
                "invalid decision API configuration for {provider}"
            ))),
        },
        None => fallback.ok_or_else(|| {
            LlmError::Configuration(format!("invalid decision API configuration for {provider}"))
        }),
        Some(_) => Err(LlmError::Configuration(format!(
            "invalid decision API configuration for {provider}"
        ))),
    }
}

fn valid_decision_endpoint(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };

    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}
