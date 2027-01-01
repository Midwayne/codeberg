//! Single-hop HTTP transport abstraction, byte-capped body reader, and timeout/cancel helpers.

use super::error::WebError;
use super::fetch::USER_AGENT;
use super::ssrf::normalize_host;
use async_trait::async_trait;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION, USER_AGENT as USER_AGENT_HEADER};
use reqwest::redirect::Policy;
use reqwest::Client;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::time::{timeout_at, Instant};
use tokio_util::sync::CancellationToken;
use url::Url;

const ACCEPT_VALUE: &str =
    "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5";

/// One HTTP hop response abstracting `reqwest::Response` vs test stubs.
pub struct RawHttpResponse {
    pub status: u16,
    pub reason: String,
    pub url: String,
    pub content_type: String,
    pub location: Option<String>,
    pub body: RawBody,
}

/// Streaming or pre-buffered HTTP body read bounded by `max_bytes`.
pub enum RawBody {
    Reqwest(reqwest::Response),
    Bytes(Vec<u8>),
}

/// Injectable single-hop HTTP transport (no automatic redirect following).
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn send(
        &self,
        url: &Url,
        addrs: &[SocketAddr],
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<RawHttpResponse, WebError>;
}

/// Default `reqwest` transport enforcing `Policy::none()` and DNS address pinning.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReqwestTransport;

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn send(
        &self,
        url: &Url,
        addrs: &[SocketAddr],
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<RawHttpResponse, WebError> {
        let mut builder = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(timeout);

        if let Some(raw_host) = url.host_str() {
            let host = normalize_host(raw_host);

            if host.parse::<IpAddr>().is_err() && !addrs.is_empty() {
                builder = builder.resolve_to_addrs(&host, addrs);
            }
        }

        let client = builder
            .build()
            .map_err(|err| WebError::Network(err.to_string()))?;

        let request = client
            .get(url.clone())
            .header(USER_AGENT_HEADER, USER_AGENT)
            .header(ACCEPT, ACCEPT_VALUE)
            .send();

        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(WebError::Cancelled),
            res = request => res.map_err(|err| map_reqwest_error(err, timeout))?,
        };

        let status = response.status();
        let headers = response.headers();

        let content_type = headers
            .get(CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        let location = headers
            .get(LOCATION)
            .and_then(|val| val.to_str().ok())
            .map(str::to_owned);

        Ok(RawHttpResponse {
            status: status.as_u16(),
            reason: status.canonical_reason().unwrap_or("").to_owned(),
            url: response.url().to_string(),
            content_type,
            location,
            body: RawBody::Reqwest(response),
        })
    }
}

/// Read at most `max_bytes` from a response body while enforcing `deadline` and `cancel`.
pub(crate) async fn read_capped(
    body: RawBody,
    max_bytes: usize,
    deadline: Instant,
    timeout_ms: u64,
    cancel: &CancellationToken,
) -> Result<(String, bool), WebError> {
    match body {
        RawBody::Bytes(bytes) => {
            let truncated = bytes.len() > max_bytes;
            let slice = if truncated {
                &bytes[..max_bytes]
            } else {
                &bytes[..]
            };

            Ok((String::from_utf8_lossy(slice).into_owned(), truncated))
        }
        RawBody::Reqwest(mut response) => {
            let mut buf = Vec::new();
            let mut truncated = false;

            loop {
                let chunk = await_with_limits(deadline, timeout_ms, cancel, response.chunk())
                    .await?
                    .map_err(|err| map_reqwest_error(err, Duration::from_millis(timeout_ms)))?;

                let Some(bytes) = chunk else {
                    break;
                };

                let remaining = max_bytes.saturating_sub(buf.len());

                if bytes.len() > remaining {
                    buf.extend_from_slice(&bytes[..remaining]);
                    truncated = true;
                    break;
                }

                buf.extend_from_slice(&bytes);
            }

            Ok((String::from_utf8_lossy(&buf).into_owned(), truncated))
        }
    }
}

/// Await `future` bounded by an absolute `deadline` and a `CancellationToken`.
pub(crate) async fn await_with_limits<T, F>(
    deadline: Instant,
    timeout_ms: u64,
    cancel: &CancellationToken,
    future: F,
) -> Result<T, WebError>
where
    F: Future<Output = T>,
{
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(WebError::Cancelled),
        result = timeout_at(deadline, future) => result.map_err(|_| WebError::Timeout { timeout_ms }),
    }
}

fn map_reqwest_error(err: reqwest::Error, timeout: Duration) -> WebError {
    if err.is_timeout() {
        WebError::Timeout {
            timeout_ms: timeout.as_millis() as u64,
        }
    } else {
        WebError::Network(err.to_string())
    }
}
