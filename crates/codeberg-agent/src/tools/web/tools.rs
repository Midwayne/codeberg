//! Tool specifications and JSON dispatch helpers for `fetch_url` and `web_search`.

use super::config::{WebConfig, MAX_SEARCH_COUNT};
use super::error::WebError;
use super::fetch::fetch_url;
use super::searxng::WebSearchProvider;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

/// JSON Schema tool definition exposed by `web_tool_specs`.
#[derive(Debug, Clone, PartialEq)]
pub struct WebToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

/// Build the enabled web tool definitions matching `agent/src/core/web/tools.ts`.
pub fn web_tool_specs(config: &WebConfig) -> Vec<WebToolSpec> {
    if !config.enabled {
        return Vec::new();
    }

    let mut specs = vec![WebToolSpec {
        name: "fetch_url",
        description: "Fetch an http(s) web page or text/JSON resource and return its readable text. \
            Private/loopback hosts are blocked unless configured otherwise; long pages are truncated.",
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "url": {
                    "type": "string",
                    "description": "Absolute http(s) URL to fetch"
                }
            },
            "required": ["url"]
        }),
    }];

    if config.search_enabled && !config.searxng_url.is_empty() {
        specs.push(WebToolSpec {
            name: "web_search",
            description: "Search the public web for documentation, API references, error \
                explanations, specs, or library sources. Returns ranked results with title, url, \
                and snippet — then use fetch_url to read the most relevant one.",
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query"
                    },
                    "count": {
                        "type": "number",
                        "description": format!(
                            "max results (default {}, max {MAX_SEARCH_COUNT})",
                            config.search_count
                        )
                    }
                },
                "required": ["query"]
            }),
        });
    }

    specs
}

/// Execute `fetch_url` and serialize the resulting `WebPage` as JSON.
pub async fn execute_fetch_url(
    url: &str,
    config: &WebConfig,
    cancel: &CancellationToken,
) -> Result<Value, WebError> {
    if !config.enabled {
        return Err(WebError::Disabled);
    }

    let page = fetch_url(url, config, cancel).await?;

    serde_json::to_value(page).map_err(|err| WebError::InvalidResponse(err.to_string()))
}

/// Execute `web_search` clamping `count` to `1..=MAX_SEARCH_COUNT`.
pub async fn execute_web_search(
    query: &str,
    count: Option<usize>,
    config: &WebConfig,
    provider: &dyn WebSearchProvider,
    cancel: &CancellationToken,
) -> Result<Value, WebError> {
    if !config.enabled {
        return Err(WebError::Disabled);
    }

    let requested = count
        .unwrap_or(config.search_count)
        .clamp(1, MAX_SEARCH_COUNT);
    let results = provider.search(query, requested, cancel).await?;

    Ok(json!({ "results": results }))
}
