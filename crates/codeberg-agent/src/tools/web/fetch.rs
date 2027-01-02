//! Bounded, cancellable `fetch_url` client with manual redirect SSRF validation.

use super::config::{WebConfig, WebPage};
use super::error::WebError;
use super::html::html_to_markdown;
use super::html_entities::cap_text;
use super::ssrf::{validate_and_resolve, HostResolver, SystemResolver};
use super::transport::{
    await_with_limits, read_capped, HttpTransport, RawHttpResponse, ReqwestTransport,
};
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub const USER_AGENT: &str = "codeberg-agent/0.1 (+https://codeberg.org)";
pub const MAX_REDIRECTS: usize = 5;

/// Fetch an HTTP(S) URL using the default system DNS resolver and `reqwest` transport.
pub async fn fetch_url(
    raw_url: &str,
    config: &WebConfig,
    cancel: &CancellationToken,
) -> Result<WebPage, WebError> {
    fetch_url_with(raw_url, config, &SystemResolver, &ReqwestTransport, cancel).await
}

/// Fetch an HTTP(S) URL with injectable DNS resolver and single-hop transport.
pub async fn fetch_url_with(
    raw_url: &str,
    config: &WebConfig,
    resolver: &dyn HostResolver,
    transport: &dyn HttpTransport,
    cancel: &CancellationToken,
) -> Result<WebPage, WebError> {
    if cancel.is_cancelled() {
        return Err(WebError::Cancelled);
    }

    let timeout_duration = Duration::from_millis(config.timeout_ms);
    let deadline = Instant::now() + timeout_duration;

    let response = fetch_no_open_redirect(
        raw_url,
        config,
        resolver,
        transport,
        deadline,
        timeout_duration,
        cancel,
    )
    .await?;

    if !(200..300).contains(&response.status) {
        return Err(WebError::HttpStatus {
            status: response.status,
            reason: response.reason,
            url: response.url,
        });
    }

    decode_page(response, config, deadline, cancel).await
}

async fn fetch_no_open_redirect(
    raw_start: &str,
    config: &WebConfig,
    resolver: &dyn HostResolver,
    transport: &dyn HttpTransport,
    deadline: Instant,
    timeout_duration: Duration,
    cancel: &CancellationToken,
) -> Result<RawHttpResponse, WebError> {
    let mut current = raw_start.to_owned();

    for hop in 0..=MAX_REDIRECTS {
        let (url, addrs) = await_with_limits(
            deadline,
            config.timeout_ms,
            cancel,
            validate_and_resolve(&current, config.allow_private, resolver),
        )
        .await??;

        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .unwrap_or(Duration::from_millis(1));

        let response = await_with_limits(
            deadline,
            config.timeout_ms,
            cancel,
            transport.send(&url, &addrs, remaining.min(timeout_duration), cancel),
        )
        .await??;

        let location = if is_redirect(response.status) {
            response.location.as_deref()
        } else {
            None
        };

        let Some(location) = location else {
            return Ok(response);
        };

        if hop >= MAX_REDIRECTS {
            return Err(WebError::TooManyRedirects {
                max_redirects: MAX_REDIRECTS,
                start: raw_start.to_owned(),
            });
        }

        let next = url.join(location).map_err(|_| WebError::InvalidRedirect {
            target: location.to_owned(),
            from: url.to_string(),
        })?;

        if url.scheme() == "https" && next.scheme() == "http" {
            return Err(WebError::InvalidRedirect {
                target: next.to_string(),
                from: url.to_string(),
            });
        }

        current = next.to_string();
    }

    Err(WebError::TooManyRedirects {
        max_redirects: MAX_REDIRECTS,
        start: raw_start.to_owned(),
    })
}

async fn decode_page(
    response: RawHttpResponse,
    config: &WebConfig,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<WebPage, WebError> {
    let final_url = response.url;
    let content_type = response.content_type;

    if !is_supported_content_type(&content_type) {
        return Ok(WebPage {
            url: final_url,
            title: String::new(),
            text: format!("[unsupported content-type: {content_type}]"),
            truncated: false,
        });
    }

    let (body, body_truncated) = read_capped(
        response.body,
        config.max_bytes,
        deadline,
        config.timeout_ms,
        cancel,
    )
    .await?;

    let is_html = content_type.contains("html")
        || (content_type.is_empty() && body.trim_start().starts_with('<'));

    if is_html {
        let (page, text_truncated) = html_to_markdown(&body, config.max_chars);

        return Ok(WebPage {
            url: final_url,
            title: page.title,
            text: page.text,
            truncated: body_truncated || text_truncated,
        });
    }

    let (text, text_truncated) = cap_text(&body, config.max_chars);

    Ok(WebPage {
        url: final_url,
        title: String::new(),
        text,
        truncated: body_truncated || text_truncated,
    })
}

fn is_supported_content_type(content_type: &str) -> bool {
    content_type.is_empty()
        || content_type.contains("html")
        || content_type.contains("json")
        || content_type.starts_with("text/")
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}
