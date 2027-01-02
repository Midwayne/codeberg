//! Provider-level YAML parsing, availability checks, and identifier validation.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::error::LlmError;
use crate::registry_types::ProviderEntry;
use crate::target_auth::has_auth_header;
use crate::target_resolver::{normalize_base_url, select_adapter, validate_base_url_for_adapter};
use crate::types::AdapterPreference;

static PROVIDER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]*$").expect("provider regex must compile"));
static ENV_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("env regex must compile"));

pub(crate) fn is_valid_provider_name(name: &str) -> bool {
    PROVIDER_RE.is_match(name)
}

pub(crate) fn is_valid_env_name(name: &str) -> bool {
    ENV_NAME_RE.is_match(name)
}

pub(crate) fn provider_available(
    providers: &BTreeMap<String, ProviderEntry>,
    provider_name: &str,
    has_env: &impl Fn(&str) -> bool,
) -> bool {
    if let Some(provider) = providers.get(provider_name) {
        if let Some(env_name) = provider.api_key_env.as_deref() {
            return has_env(env_name);
        }

        if has_auth_header(&provider.headers) {
            return true;
        }
    }

    match provider_name {
        "openai" => has_env("OPENAI_API_KEY"),
        "anthropic" => has_env("ANTHROPIC_API_KEY"),
        "google" | "gemini" => has_env("GOOGLE_GENERATIVE_AI_API_KEY") || has_env("GEMINI_API_KEY"),
        "openrouter" => has_env("OPENROUTER_API_KEY"),
        "cloudflare" => has_env("CLOUDFLARE_API_TOKEN") || has_env("CLOUDFLARE_API_KEY"),
        "typesafe" => has_env("TYPESAFE_API_KEY"),
        _ => false,
    }
}

pub(crate) fn parse_provider_entry(
    name: &str,
    def: &Map<String, Value>,
) -> Result<ProviderEntry, LlmError> {
    let adapter = match def.get("adapter") {
        None => None,
        Some(v) => Some(parse_adapter(v, name)?),
    };

    let adapter_kind = select_adapter(name, adapter);

    let base_url = match def.get("base_url").or_else(|| def.get("baseURL")) {
        None => None,
        Some(Value::String(s)) => {
            let normalized = normalize_base_url(s)?;
            validate_base_url_for_adapter(&normalized, adapter_kind)?;
            Some(normalized)
        }
        Some(_) => {
            return Err(LlmError::Configuration(format!(
                "invalid base_url for provider {name}"
            )));
        }
    };

    let api_key_env = match def.get("api_key_env").or_else(|| def.get("apiKeyEnv")) {
        None => None,
        Some(Value::String(s)) if is_valid_env_name(s) => Some(s.clone()),
        Some(_) => {
            return Err(LlmError::Configuration(format!(
                "invalid api_key_env for provider {name}"
            )));
        }
    };

    let headers = parse_headers(name, def.get("headers"))?;

    Ok(ProviderEntry {
        name: name.to_owned(),
        adapter,
        base_url,
        api_key_env,
        headers,
    })
}

fn parse_adapter(value: &Value, provider: &str) -> Result<AdapterPreference, LlmError> {
    match value.as_str() {
        Some("openai") => Ok(AdapterPreference::OpenAi),
        Some("openai_resp" | "openai-resp") => Ok(AdapterPreference::OpenAiResp),
        Some("anthropic") => Ok(AdapterPreference::Anthropic),
        Some("gemini" | "google") => Ok(AdapterPreference::Gemini),
        Some("openai_compatible" | "openai-compatible") => Ok(AdapterPreference::OpenAiCompatible),
        _ => Err(LlmError::Configuration(format!(
            "invalid adapter for provider {provider}"
        ))),
    }
}

fn parse_headers(
    provider: &str,
    raw_headers: Option<&Value>,
) -> Result<BTreeMap<String, String>, LlmError> {
    let mut headers = BTreeMap::new();

    let Some(value) = raw_headers else {
        return Ok(headers);
    };

    let Some(map) = value.as_object() else {
        return Err(LlmError::Configuration(format!(
            "invalid headers for provider {provider}"
        )));
    };

    for (k, v) in map {
        let Some(val) = v.as_str() else {
            return Err(LlmError::Configuration(format!(
                "header value for {provider}.{k} must be a string"
            )));
        };

        headers.insert(k.clone(), val.to_owned());
    }

    Ok(headers)
}
