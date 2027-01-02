//! SearXNG JSON API client implementing the `WebSearchProvider` trait.

use super::config::{WebConfig, WebSearchResult};
use super::error::WebError;
use super::fetch::USER_AGENT;
use super::transport::{await_with_limits, read_capped, RawBody};
use async_trait::async_trait;
use reqwest::header::{ACCEPT, USER_AGENT as USER_AGENT_HEADER};
use reqwest::redirect::Policy;
use reqwest::Client;
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;

const MAX_SEARCH_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Pluggable web search backend mirroring `agent/src/core/web/search/provider.ts`.
#[async_trait]
pub trait WebSearchProvider: Send + Sync {
    fn name(&self) -> &'static str;

    async fn search(
        &self,
        query: &str,
        count: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<WebSearchResult>, WebError>;
}

/// Self-hosted SearXNG adapter querying `<base_url>/search?q=<query>&format=json`.
#[derive(Debug, Clone)]
pub struct SearxngProvider {
    base_url: String,
    timeout_ms: u64,
    client: Client,
}

#[derive(Debug, Deserialize)]
struct SearxngResponse {
    #[serde(default)]
    results: Vec<SearxngItem>,
}

#[derive(Debug, Deserialize)]
struct SearxngItem {
    #[serde(default)]
    title: String,

    #[serde(default)]
    url: String,

    #[serde(default)]
    content: String,
}

impl SearxngProvider {
    /// Construct a SearXNG search client targeting the operator-configured `base_url`.
    pub fn new(base_url: impl Into<String>, timeout_ms: u64) -> Result<Self, WebError> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_owned();

        let parsed = Url::parse(&base_url).map_err(|_| WebError::InvalidUrl {
            raw: base_url.clone(),
        })?;

        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(WebError::UnsupportedScheme {
                scheme: format!("{}:", parsed.scheme()),
            });
        }

        if parsed.host_str().is_none() {
            return Err(WebError::InvalidUrl { raw: base_url });
        }

        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_millis(timeout_ms))
            .build()
            .map_err(|err| WebError::Network(err.to_string()))?;

        Ok(Self {
            base_url,
            timeout_ms,
            client,
        })
    }

    fn build_search_url(&self, query: &str) -> Result<Url, WebError> {
        let base = format!("{}/", self.base_url);
        let mut url = Url::parse(&base)
            .and_then(|u| u.join("search"))
            .map_err(|_| WebError::InvalidUrl {
                raw: self.base_url.clone(),
            })?;

        url.query_pairs_mut()
            .append_pair("q", query)
            .append_pair("format", "json");

        Ok(url)
    }
}

#[async_trait]
impl WebSearchProvider for SearxngProvider {
    fn name(&self) -> &'static str {
        "searxng"
    }

    async fn search(
        &self,
        query: &str,
        count: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<WebSearchResult>, WebError> {
        if cancel.is_cancelled() {
            return Err(WebError::Cancelled);
        }

        let url = self.build_search_url(query)?;
        let deadline = Instant::now() + Duration::from_millis(self.timeout_ms);

        let request = self
            .client
            .get(url)
            .header(ACCEPT, "application/json")
            .header(USER_AGENT_HEADER, USER_AGENT)
            .send();

        let response = await_with_limits(deadline, self.timeout_ms, cancel, request)
            .await?
            .map_err(|err| {
                if err.is_timeout() {
                    WebError::Timeout {
                        timeout_ms: self.timeout_ms,
                    }
                } else {
                    WebError::Network(err.to_string())
                }
            })?;

        let status = response.status();

        if !status.is_success() {
            return Err(WebError::SearchFailed {
                status: status.as_u16(),
                reason: status.canonical_reason().unwrap_or("").to_owned(),
            });
        }

        let (body, _truncated) = read_capped(
            RawBody::Reqwest(response),
            MAX_SEARCH_RESPONSE_BYTES,
            deadline,
            self.timeout_ms,
            cancel,
        )
        .await?;

        let payload: SearxngResponse = serde_json::from_str(&body)
            .map_err(|err| WebError::InvalidResponse(format!("invalid SearXNG JSON: {err}")))?;

        Ok(payload
            .results
            .into_iter()
            .map(|item| WebSearchResult {
                title: item.title.trim().to_owned(),
                url: item.url.trim().to_owned(),
                snippet: item.content.trim().to_owned(),
            })
            .filter(|item| !item.url.is_empty())
            .take(count)
            .collect())
    }
}

/// Resolve the configured search provider, or `None` when search is disabled or unconfigured.
pub fn search_provider_from_config(
    config: &WebConfig,
) -> Result<Option<Arc<dyn WebSearchProvider>>, WebError> {
    if !config.enabled || !config.search_enabled || config.searxng_url.is_empty() {
        return Ok(None);
    }

    let provider = SearxngProvider::new(&config.searxng_url, config.timeout_ms)?;

    Ok(Some(Arc::new(provider)))
}
