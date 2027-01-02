//! Structured errors for web fetching and search tools.

use thiserror::Error;

/// Errors returned by web URL fetching, SSRF guards, and search providers.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WebError {
    #[error("invalid URL: {raw}")]
    InvalidUrl { raw: String },

    #[error("unsupported URL scheme \"{scheme}\" — only http and https are allowed")]
    UnsupportedScheme { scheme: String },

    #[error("{message}")]
    SsrfBlocked { host: String, message: String },

    #[error("too many redirects (>{max_redirects}) starting at {start}")]
    TooManyRedirects { max_redirects: usize, start: String },

    #[error("invalid redirect target \"{target}\" from {from}")]
    InvalidRedirect { target: String, from: String },

    #[error("fetch failed: {status} {reason} for {url}")]
    HttpStatus {
        status: u16,
        reason: String,
        url: String,
    },

    #[error("web search failed: {status} {reason} (is the SearXNG JSON format enabled?)")]
    SearchFailed { status: u16, reason: String },

    #[error("request timed out after {timeout_ms}ms")]
    Timeout { timeout_ms: u64 },

    #[error("request cancelled")]
    Cancelled,

    #[error("network error: {0}")]
    Network(String),

    #[error("invalid response: {0}")]
    InvalidResponse(String),

    #[error("web tools are disabled (CODEBERG_WEB_USE is off)")]
    Disabled,
}

impl WebError {
    /// Stable machine-readable error code for tool results and logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidUrl { .. } => "invalid_url",
            Self::UnsupportedScheme { .. } => "unsupported_scheme",
            Self::SsrfBlocked { .. } => "ssrf_blocked",
            Self::TooManyRedirects { .. } => "too_many_redirects",
            Self::InvalidRedirect { .. } => "invalid_redirect",
            Self::HttpStatus { .. } => "http_error",
            Self::SearchFailed { .. } => "search_failed",
            Self::Timeout { .. } => "timeout",
            Self::Cancelled => "cancelled",
            Self::Network(_) => "network_error",
            Self::InvalidResponse(_) => "invalid_response",
            Self::Disabled => "web_disabled",
        }
    }
}
