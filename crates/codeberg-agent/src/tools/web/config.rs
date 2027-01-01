//! Configuration and shared data types for web fetch and search tools.

use serde::{Deserialize, Serialize};

pub const DEFAULT_MAX_BYTES: usize = 1_500_000;
pub const DEFAULT_MAX_CHARS: usize = 20_000;
pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_SEARCH_COUNT: usize = 6;
pub const MAX_SEARCH_COUNT: usize = 10;

/// Web tool configuration matching `agent/src/core/web/config.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebConfig {
    /// Master switch (`CODEBERG_WEB_USE`), enabled by default.
    pub enabled: bool,

    /// Search opt-in (`CODEBERG_WEB_SEARCH_USE`), disabled by default.
    pub search_enabled: bool,

    /// SearXNG base URL (`CODEBERG_SEARXNG_URL`), trailing slashes stripped.
    pub searxng_url: String,

    /// Maximum raw bytes read from a fetched response body.
    pub max_bytes: usize,

    /// Maximum Unicode characters of extracted text returned to the model.
    pub max_chars: usize,

    /// Overall request timeout in milliseconds (including redirects and body read).
    pub timeout_ms: u64,

    /// Default number of search results returned by `web_search`.
    pub search_count: usize,

    /// Allow fetching private/loopback hosts (`CODEBERG_WEB_ALLOW_PRIVATE`).
    pub allow_private: bool,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            search_enabled: false,
            searxng_url: String::new(),
            max_bytes: DEFAULT_MAX_BYTES,
            max_chars: DEFAULT_MAX_CHARS,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            search_count: DEFAULT_SEARCH_COUNT,
            allow_private: false,
        }
    }
}

impl WebConfig {
    /// Load configuration from the process environment.
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Load configuration via an arbitrary key-lookup closure (for unit tests).
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let searxng_url = lookup("CODEBERG_SEARXNG_URL")
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/')
            .to_owned();

        Self {
            enabled: env_flag(lookup("CODEBERG_WEB_USE").as_deref(), true),
            search_enabled: env_flag(lookup("CODEBERG_WEB_SEARCH_USE").as_deref(), false),
            searxng_url,
            max_bytes: positive_usize(
                lookup("CODEBERG_WEB_MAX_BYTES").as_deref(),
                DEFAULT_MAX_BYTES,
            ),
            max_chars: positive_usize(
                lookup("CODEBERG_WEB_MAX_CHARS").as_deref(),
                DEFAULT_MAX_CHARS,
            ),
            timeout_ms: positive_u64(
                lookup("CODEBERG_WEB_TIMEOUT_MS").as_deref(),
                DEFAULT_TIMEOUT_MS,
            ),
            search_count: positive_usize(
                lookup("CODEBERG_WEB_SEARCH_COUNT").as_deref(),
                DEFAULT_SEARCH_COUNT,
            ),
            allow_private: env_flag(lookup("CODEBERG_WEB_ALLOW_PRIVATE").as_deref(), false),
        }
    }
}

/// Readable output returned by `fetch_url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPage {
    /// Final URL after following validated redirects.
    pub url: String,

    /// Page `<title>`, when present.
    pub title: String,

    /// Extracted Markdown/plain text, whitespace-normalized.
    pub text: String,

    /// True when the response body or extracted text was cut to fit caps.
    pub truncated: bool,
}

/// Provider-agnostic search hit returned by `web_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/// Match Node's `envFlag`: unset/blank uses `fallback`; any spelling other than 0/false/off/no is on.
pub fn env_flag(value: Option<&str>, fallback: bool) -> bool {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback;
    };

    !matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

fn positive_usize(value: Option<&str>, fallback: usize) -> usize {
    positive_u64(value, fallback as u64)
        .try_into()
        .unwrap_or(fallback)
}

fn positive_u64(value: Option<&str>, fallback: u64) -> u64 {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback;
    };

    trimmed
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.0)
        .map(|n| n.floor() as u64)
        .filter(|n| *n > 0)
        .unwrap_or(fallback)
}
