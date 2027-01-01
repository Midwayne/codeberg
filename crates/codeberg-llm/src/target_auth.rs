//! Credential and custom HTTP header resolution helpers for `target_resolver`.

use genai::resolver::AuthData;
use genai::Headers;

use crate::error::LlmError;
use crate::types::ModelTarget;

pub(crate) struct ResolvedAuth {
    pub auth: AuthData,
    pub auth_env: Option<String>,
    pub anonymous: bool,
    pub cacheable: bool,
}

pub(crate) fn resolve_auth(provider: &str, target: &ModelTarget) -> Result<ResolvedAuth, LlmError> {
    if let Some(api_key) = &target.api_key {
        return Ok(ResolvedAuth {
            auth: AuthData::from_single(api_key.clone()),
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
            auth_env: Some(trimmed.to_owned()),
            anonymous: false,
            cacheable: true,
        });
    }

    if has_auth_header(target) {
        return Ok(ResolvedAuth {
            auth: AuthData::from_single(""),
            auth_env: None,
            anonymous: true,
            cacheable: true,
        });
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
            auth_env: Some(env_name.to_owned()),
            anonymous: false,
            cacheable: true,
        });
    }

    Err(LlmError::Configuration(format!(
        "provider '{provider}' requires api_key_env or an Authorization header"
    )))
}

pub(crate) fn build_headers(target: &ModelTarget) -> Result<Headers, LlmError> {
    let mut pairs = Vec::with_capacity(target.headers.len());

    for (name, value) in &target.headers {
        let clean_name = name.trim();

        if clean_name.is_empty()
            || clean_name.contains(['\r', '\n'])
            || value.contains(['\r', '\n'])
        {
            return Err(LlmError::Configuration(format!(
                "invalid custom header name or value for '{clean_name}'"
            )));
        }

        pairs.push((clean_name.to_owned(), value.clone()));
    }

    Ok(Headers::from(pairs))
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

fn has_auth_header(target: &ModelTarget) -> bool {
    target.headers.keys().any(|name| {
        let lower = name.to_ascii_lowercase();
        lower == "authorization" || lower == "x-api-key" || lower == "x-goog-api-key"
    })
}
