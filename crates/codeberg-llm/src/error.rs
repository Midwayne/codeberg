//! Error taxonomy with stable error codes and credential redaction.

use std::sync::LazyLock;

use genai::Error as GenaiError;
use regex::{Captures, Regex};
use thiserror::Error;

const MAX_ERROR_CHARS: usize = 512;

static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]+",
        r"(?i)(Basic\s+)[A-Za-z0-9+/=]+",
        r"\bsk-(?:ant|proj|live|test)?-[A-Za-z0-9_-]{8,}\b",
        r"\bsk-[A-Za-z0-9_-]{16,}\b",
        r"\bAIza[0-9A-Za-z_-]{16,}\b",
        r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{16,}\b",
        r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b",
        r#"(?i)((?:x-goog-api-key|x-api-key|api[_-]?key|token|secret|password|authorization)["']?\s*[=:]\s*["'])[^"']+"#,
        r#"(?i)((?:x-goog-api-key|x-api-key|api[_-]?key|token|secret|password|authorization)["']?\s*[=:]\s*)[^\s,;'"`}\]]+"#,
    ]
    .into_iter()
    .map(|pattern| Regex::new(pattern).expect("secret redaction regex must compile"))
    .collect()
});

/// Stable error types returned by LLM provider, registry, and pricing operations.
#[derive(Debug, Error)]
pub enum LlmError {
    #[error("configuration error: {0}")]
    Configuration(String),

    #[error("authentication error: {0}")]
    Auth(String),

    #[error("rate limited: {message}")]
    RateLimited {
        message: String,
        retry_after_ms: Option<u64>,
    },

    #[error("provider request failed: {message}")]
    Provider { code: Option<u16>, message: String },

    #[error("request cancelled")]
    Cancelled,

    #[error("request timed out: {0}")]
    Timeout(String),

    #[error("invalid provider response: {0}")]
    InvalidResponse(String),
}

impl LlmError {
    /// Returns the stable machine-readable code for this error variant.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Configuration(_) => "configuration_error",
            Self::Auth(_) => "auth_error",
            Self::RateLimited { .. } => "rate_limited",
            Self::Provider { .. } => "provider_error",
            Self::Cancelled => "cancelled",
            Self::Timeout(_) => "timeout",
            Self::InvalidResponse(_) => "invalid_response",
        }
    }
}

impl From<GenaiError> for LlmError {
    fn from(error: GenaiError) -> Self {
        classify_genai_error(error)
    }
}

/// Redacts likely credentials, collapses newlines, and bounds error length.
pub fn sanitize_error_message(raw: &str) -> String {
    let trimmed = raw.trim();

    if trimmed.is_empty() {
        return "provider_request_failed".to_owned();
    }

    let mut text = trimmed
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .collect::<String>();

    for pattern in SECRET_PATTERNS.iter() {
        text = pattern
            .replace_all(&text, |caps: &Captures<'_>| {
                let prefix = caps.get(1).map_or("", |m| m.as_str());
                format!("{prefix}[redacted]")
            })
            .into_owned();
    }

    truncate_chars(&text, MAX_ERROR_CHARS)
}

/// Maps a `genai::Error` to `LlmError` while scrubbing secrets from error text.
pub fn classify_genai_error(error: GenaiError) -> LlmError {
    let inner = match &error {
        GenaiError::WebStream { error: boxed, .. } => boxed.downcast_ref::<GenaiError>(),
        _ => None,
    };
    let effective = inner.unwrap_or(&error);
    let status = effective
        .status()
        .or(match effective {
            GenaiError::StreamResponseNotSse { status, .. } => Some(*status),
            _ => None,
        })
        .map(|s| s.as_u16());
    let retry_after_ms = extract_retry_after_ms(effective);
    let message = sanitize_error_message(&error.to_string());

    if status == Some(401) || status == Some(403) {
        return LlmError::Auth(message);
    }

    if status == Some(429) {
        return LlmError::RateLimited {
            message,
            retry_after_ms,
        };
    }

    if status == Some(408)
        || status == Some(504)
        || is_timeout_error(effective)
        || is_timeout_error(&error)
    {
        return LlmError::Timeout(message);
    }

    match effective {
        GenaiError::RequiresApiKey { .. }
        | GenaiError::NoAuthResolver { .. }
        | GenaiError::NoAuthData { .. }
        | GenaiError::Resolver { .. }
        | GenaiError::ModelMapperFailed { .. }
        | GenaiError::AdapterKindMismatch { .. }
        | GenaiError::ClientBuildFail { .. }
        | GenaiError::AdapterNotSupported { .. }
        | GenaiError::ChatReqHasNoMessages { .. }
        | GenaiError::LastChatMessageIsNotUser { .. }
        | GenaiError::MessageRoleNotSupported { .. }
        | GenaiError::MessageContentTypeNotSupported { .. }
        | GenaiError::JsonModeWithoutInstruction
        | GenaiError::VerbosityParsing { .. }
        | GenaiError::ReasoningParsingError { .. }
        | GenaiError::ServiceTierParsing { .. }
        | GenaiError::PromptCacheRetentionParsing { .. }
        | GenaiError::CacheBreakpointNoEligibleContent { .. } => LlmError::Configuration(message),

        GenaiError::NoChatResponse { .. }
        | GenaiError::InvalidJsonResponseElement { .. }
        | GenaiError::ChatResponseGeneration { .. }
        | GenaiError::StreamParse { .. }
        | GenaiError::JsonValueExt(_)
        | GenaiError::SerdeJson(_) => LlmError::InvalidResponse(message),

        GenaiError::WebAdapterCall { .. }
        | GenaiError::WebModelCall { .. }
        | GenaiError::ChatResponse { .. }
        | GenaiError::WebStream { .. }
        | GenaiError::HttpError { .. }
        | GenaiError::StreamResponseNotSse { .. }
        | GenaiError::Internal(_) => LlmError::Provider {
            code: status,
            message,
        },
    }
}

fn extract_retry_after_ms(error: &GenaiError) -> Option<u64> {
    let headers = error.headers()?;

    if let Some(ms) = headers
        .get("retry-after-ms")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return Some(ms);
    }

    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|secs| secs.saturating_mul(1_000))
}

fn is_timeout_error(error: &GenaiError) -> bool {
    let text = error.to_string().to_ascii_lowercase();
    text.contains("timed out") || text.contains("timeout")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();

    if chars.next().is_none() {
        return collected;
    }

    let head: String = collected
        .chars()
        .take(max_chars.saturating_sub(3))
        .collect();
    format!("{head}...")
}
