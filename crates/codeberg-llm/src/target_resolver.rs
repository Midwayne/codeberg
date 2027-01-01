//! Resolves `ModelTarget` values into `genai` adapter, endpoint, auth, and header settings.

use genai::adapter::AdapterKind;
use genai::resolver::{AuthData, Endpoint};
use genai::Headers;
use url::Url;

use crate::error::LlmError;
use crate::target_auth::resolve_auth_and_headers;
use crate::types::{AdapterPreference, ModelTarget};

/// Resolved `genai` routing details for one `ModelTarget`.
#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub adapter_kind: AdapterKind,
    pub model_name: String,
    pub endpoint: Endpoint,
    pub auth: AuthData,
    pub headers: Headers,
    pub cache_key: Option<ClientCacheKey>,
}

/// Non-secret key used to reuse pooled `genai::Client` instances safely.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClientCacheKey {
    pub adapter_name: &'static str,
    pub base_url: Option<String>,
    pub auth_env: Option<String>,
    pub anonymous: bool,
}

/// Resolves a `ModelTarget` into concrete `genai` transport configuration.
pub fn resolve_target(target: &ModelTarget) -> Result<ResolvedTarget, LlmError> {
    let provider = target.provider.trim().to_ascii_lowercase();
    let model_name = target.model.trim().to_owned();

    if provider.is_empty() {
        return Err(LlmError::Configuration(
            "model provider cannot be empty".to_owned(),
        ));
    }

    if model_name.is_empty() {
        return Err(LlmError::Configuration(
            "model name cannot be empty".to_owned(),
        ));
    }

    let adapter_kind = select_adapter(&provider, target.adapter);
    let normalized_url = match target.base_url.as_deref() {
        Some(raw) => {
            let url = normalize_base_url(raw)?;
            validate_base_url_for_adapter(&url, adapter_kind)?;
            Some(url)
        }
        None => default_base_url(&provider).map(str::to_owned),
    };

    let endpoint = match &normalized_url {
        Some(url) => Endpoint::from_owned(url.clone()),
        None => default_endpoint_for(adapter_kind),
    };

    let resolved_auth =
        resolve_auth_and_headers(&provider, adapter_kind, &endpoint, &model_name, target)?;

    let cache_key = resolved_auth.cacheable.then(|| ClientCacheKey {
        adapter_name: adapter_kind.as_str(),
        base_url: normalized_url,
        auth_env: resolved_auth.auth_env,
        anonymous: resolved_auth.anonymous,
    });

    Ok(ResolvedTarget {
        adapter_kind,
        model_name,
        endpoint,
        auth: resolved_auth.auth,
        headers: resolved_auth.headers,
        cache_key,
    })
}

/// Normalizes a provider base URL so `Url::join("chat/completions")` keeps path prefixes.
pub fn normalize_base_url(raw: &str) -> Result<String, LlmError> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|err| {
        LlmError::Configuration(format!("invalid provider base_url '{trimmed}': {err}"))
    })?;

    match parsed.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(LlmError::Configuration(format!(
                "unsupported provider base_url scheme '{scheme}'"
            )));
        }
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(LlmError::Configuration(
            "provider base_url must not contain embedded credentials".to_owned(),
        ));
    }

    if parsed.fragment().is_some() {
        return Err(LlmError::Configuration(
            "provider base_url must not contain a URL fragment".to_owned(),
        ));
    }

    let mut normalized = parsed;

    if !normalized.path().ends_with('/') {
        let path = format!("{}/", normalized.path());
        normalized.set_path(&path);
    }

    Ok(normalized.to_string())
}

pub(crate) fn validate_base_url_for_adapter(
    normalized: &str,
    adapter_kind: AdapterKind,
) -> Result<(), LlmError> {
    if matches!(
        adapter_kind,
        AdapterKind::OpenAI | AdapterKind::OpenAIResp | AdapterKind::OpenRouter
    ) {
        return Ok(());
    }

    let parsed = Url::parse(normalized).map_err(|err| {
        LlmError::Configuration(format!("invalid provider base_url '{normalized}': {err}"))
    })?;

    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(LlmError::Configuration(format!(
            "provider base_url for adapter '{}' must not contain query parameters or fragments",
            adapter_kind.as_str()
        )));
    }

    Ok(())
}

pub(crate) fn select_adapter(provider: &str, preference: Option<AdapterPreference>) -> AdapterKind {
    if let Some(pref) = preference {
        return match pref {
            AdapterPreference::OpenAi | AdapterPreference::OpenAiCompatible => AdapterKind::OpenAI,
            AdapterPreference::OpenAiResp => AdapterKind::OpenAIResp,
            AdapterPreference::Anthropic => AdapterKind::Anthropic,
            AdapterPreference::Gemini => AdapterKind::Gemini,
        };
    }

    match provider {
        "openai" | "thinktank" => AdapterKind::OpenAIResp,
        "anthropic" => AdapterKind::Anthropic,
        "google" | "gemini" => AdapterKind::Gemini,
        "openrouter" => AdapterKind::OpenRouter,
        _ => AdapterKind::OpenAI,
    }
}

fn default_base_url(provider: &str) -> Option<&'static str> {
    match provider {
        "openrouter" => Some("https://openrouter.ai/api/v1/"),
        "typesafe" => Some("https://api.typesafe.ai/v1/"),
        _ => None,
    }
}

fn default_endpoint_for(adapter_kind: AdapterKind) -> Endpoint {
    match adapter_kind {
        AdapterKind::Anthropic => Endpoint::from_static("https://api.anthropic.com/v1/"),
        AdapterKind::Gemini => {
            Endpoint::from_static("https://generativelanguage.googleapis.com/v1beta/")
        }
        AdapterKind::OpenRouter => Endpoint::from_static("https://openrouter.ai/api/v1/"),
        _ => Endpoint::from_static("https://api.openai.com/v1/"),
    }
}
