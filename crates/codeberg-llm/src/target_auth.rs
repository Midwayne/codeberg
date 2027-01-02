//! Credential and custom HTTP header resolution helpers for `target_resolver`.

use genai::adapter::AdapterKind;
use genai::resolver::{AuthData, Endpoint};
use genai::Headers;

use crate::error::LlmError;
use crate::target_headers::{build_header_pairs, stream_service_url};
use crate::types::ModelTarget;

pub(crate) use crate::target_headers::has_auth_header;

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub(crate) struct ResolvedAuth {
    pub auth: AuthData,
    pub headers: Headers,
    pub auth_env: Option<String>,
    pub anonymous: bool,
    pub cacheable: bool,
}

pub(crate) fn resolve_auth_and_headers(
    provider: &str,
    adapter_kind: AdapterKind,
    endpoint: &Endpoint,
    model_name: &str,
    target: &ModelTarget,
) -> Result<ResolvedAuth, LlmError> {
    let canonical_pairs = build_header_pairs(target)?;

    if let Some(api_key) = &target.api_key {
        return Ok(ResolvedAuth {
            auth: AuthData::from_single(api_key.clone()),
            headers: Headers::from(canonical_pairs),
            auth_env: None,
            anonymous: false,
            cacheable: false,
        });
    }

    if let Some(env_name) = target.api_key_env.as_deref() {
        let trimmed = env_name.trim();

        if trimmed.is_empty() {
            return Err(LlmError::Configuration(
                "api_key_env cannot be empty".to_owned(),
            ));
        }

        return Ok(ResolvedAuth {
            auth: AuthData::from_env(trimmed),
            headers: Headers::from(canonical_pairs),
            auth_env: Some(trimmed.to_owned()),
            anonymous: false,
            cacheable: true,
        });
    }

    if has_auth_header(&target.headers) {
        return resolve_custom_header_auth(adapter_kind, endpoint, model_name, canonical_pairs);
    }

    let default_env = match provider {
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "openai" => Some("OPENAI_API_KEY"),
        "google" | "gemini" => Some(pick_gemini_env()),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        "typesafe" => Some("TYPESAFE_API_KEY"),
        "cloudflare" => Some(pick_cloudflare_env()),
        _ => None,
    };

    if let Some(env_name) = default_env {
        return Ok(ResolvedAuth {
            auth: AuthData::from_env(env_name),
            headers: Headers::from(canonical_pairs),
            auth_env: Some(env_name.to_owned()),
            anonymous: false,
            cacheable: true,
        });
    }

    Err(LlmError::Configuration(format!(
        "provider '{provider}' requires api_key_env or an Authorization header"
    )))
}

fn resolve_custom_header_auth(
    adapter_kind: AdapterKind,
    endpoint: &Endpoint,
    model_name: &str,
    pairs: Vec<(String, String)>,
) -> Result<ResolvedAuth, LlmError> {
    if let Some((key, remaining)) = extract_native_auth_key(adapter_kind, &pairs) {
        return Ok(ResolvedAuth {
            auth: AuthData::from_single(key),
            headers: Headers::from(remaining),
            auth_env: None,
            anonymous: false,
            cacheable: false,
        });
    }

    let url = stream_service_url(adapter_kind, endpoint, model_name)?;
    let mut override_pairs = Vec::with_capacity(pairs.len() + 1);

    if adapter_kind == AdapterKind::Anthropic
        && !pairs
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("anthropic-version"))
    {
        override_pairs.push(("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned()));
    }

    override_pairs.extend(pairs);

    Ok(ResolvedAuth {
        auth: AuthData::RequestOverride {
            url,
            headers: Headers::from(override_pairs),
        },
        headers: Headers::default(),
        auth_env: None,
        anonymous: true,
        cacheable: false,
    })
}

fn extract_native_auth_key(
    adapter_kind: AdapterKind,
    pairs: &[(String, String)],
) -> Option<(String, Vec<(String, String)>)> {
    let native_name = match adapter_kind {
        AdapterKind::OpenAI | AdapterKind::OpenAIResp | AdapterKind::OpenRouter => "Authorization",
        AdapterKind::Anthropic => "x-api-key",
        AdapterKind::Gemini => "x-goog-api-key",
        _ => return None,
    };

    let raw_value = pairs
        .iter()
        .rev()
        .find(|(name, _)| name == native_name)
        .map(|(_, value)| value.as_str())?;

    let key = if native_name == "Authorization" {
        raw_value.strip_prefix("Bearer ")?.to_owned()
    } else {
        raw_value.to_owned()
    };

    let remaining = pairs
        .iter()
        .filter(|(name, _)| name != native_name)
        .cloned()
        .collect();

    Some((key, remaining))
}

fn pick_gemini_env() -> &'static str {
    if std::env::var_os("GOOGLE_GENERATIVE_AI_API_KEY").is_some_and(|v| !v.is_empty()) {
        "GOOGLE_GENERATIVE_AI_API_KEY"
    } else if std::env::var_os("GEMINI_API_KEY").is_some_and(|v| !v.is_empty()) {
        "GEMINI_API_KEY"
    } else {
        "GOOGLE_GENERATIVE_AI_API_KEY"
    }
}

fn pick_cloudflare_env() -> &'static str {
    if std::env::var_os("CLOUDFLARE_API_TOKEN").is_some_and(|v| !v.is_empty()) {
        "CLOUDFLARE_API_TOKEN"
    } else {
        "CLOUDFLARE_API_KEY"
    }
}
