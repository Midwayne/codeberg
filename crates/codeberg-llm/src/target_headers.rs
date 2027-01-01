//! Custom HTTP header canonicalization and streaming service URL builders for `target_auth`.

use std::collections::BTreeMap;

use genai::adapter::AdapterKind;
use genai::resolver::Endpoint;
use url::Url;

use crate::error::LlmError;
use crate::types::ModelTarget;

/// Returns `true` when `headers` includes a recognized authentication header.
pub(crate) fn has_auth_header(headers: &BTreeMap<String, String>) -> bool {
    headers.keys().any(|name| is_auth_header_name(name))
}

fn is_auth_header_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "authorization" || lower == "x-api-key" || lower == "x-goog-api-key"
}

pub(crate) fn build_header_pairs(target: &ModelTarget) -> Result<Vec<(String, String)>, LlmError> {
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

        pairs.push((canonical_header_name(clean_name), value.clone()));
    }

    Ok(pairs)
}

fn canonical_header_name(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "authorization" => "Authorization".to_owned(),
        "x-api-key" => "x-api-key".to_owned(),
        "x-goog-api-key" => "x-goog-api-key".to_owned(),
        "anthropic-version" => "anthropic-version".to_owned(),
        _ => name.to_owned(),
    }
}

pub(crate) fn stream_service_url(
    adapter_kind: AdapterKind,
    endpoint: &Endpoint,
    model_name: &str,
) -> Result<String, LlmError> {
    let base_url = endpoint.base_url();

    match adapter_kind {
        AdapterKind::Anthropic => Ok(format!("{base_url}messages")),
        AdapterKind::Gemini => Ok(format!(
            "{base_url}models/{model_name}:streamGenerateContent?alt=sse"
        )),
        AdapterKind::OpenAIResp => join_preserving_query(base_url, "responses"),
        _ => join_preserving_query(base_url, "chat/completions"),
    }
}

fn join_preserving_query(base_url: &str, suffix: &str) -> Result<String, LlmError> {
    let parsed = Url::parse(base_url).map_err(|err| {
        LlmError::Configuration(format!("invalid provider base_url '{base_url}': {err}"))
    })?;
    let query = parsed.query().map(str::to_owned);
    let mut joined = parsed.join(suffix).map_err(|err| {
        LlmError::Configuration(format!(
            "cannot join '{suffix}' onto base_url '{base_url}': {err}"
        ))
    })?;

    if let Some(q) = query {
        joined.set_query(Some(&q));
    }

    Ok(joined.to_string())
}
