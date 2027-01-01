//! Native web tools: SSRF-safe `fetch_url`, HTML-to-Markdown extraction, and SearXNG search.

pub mod config;
pub mod error;
pub mod fetch;
pub mod html;
mod html_entities;
mod html_format;
pub mod searxng;
pub mod ssrf;
pub mod tools;
pub mod transport;

#[cfg(test)]
mod tests;

pub use config::{
    env_flag, WebConfig, WebPage, WebSearchResult, DEFAULT_MAX_BYTES, DEFAULT_MAX_CHARS,
    DEFAULT_SEARCH_COUNT, DEFAULT_TIMEOUT_MS, MAX_SEARCH_COUNT,
};
pub use error::WebError;
pub use fetch::{fetch_url, fetch_url_with, MAX_REDIRECTS};
pub use html::{html_to_markdown, html_to_text, ExtractedPage};
pub use searxng::{search_provider_from_config, SearxngProvider, WebSearchProvider};
pub use ssrf::{
    is_private_host, is_private_ip, is_private_ipv4, is_private_ipv6, validate_and_resolve,
    validate_url, HostResolver, SystemResolver,
};
pub use tools::{execute_fetch_url, execute_web_search, web_tool_specs, WebToolSpec};
pub use transport::{HttpTransport, RawBody, RawHttpResponse, ReqwestTransport};
