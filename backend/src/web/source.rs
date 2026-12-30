//! Explicit, private opt-in for unambiguous project citation reads.
use super::{projects::text, JSON_HEADERS};
use axum::extract::Query;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::ProjectRegistry;
use serde::Deserialize;
use serde_json::Value;
use std::future::Future;
use std::io;
use std::time::Duration;
use tokio::time::timeout;

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

#[derive(Clone)]
pub(super) struct SourceReader;

#[derive(Deserialize)]
struct Citation {
    path: String,
    line: Option<usize>,
}

pub(super) async fn read(
    headers: &HeaderMap,
    uri: &Uri,
    registry: ProjectRegistry,
) -> Option<Response> {
    // Node owns default selection and ambiguous or malformed requests.
    let mut selections = headers.get_all("x-codeberg-project").iter();
    let id = selections.next()?.to_str().ok()?;
    if selections.next().is_some() {
        return None;
    }

    let Query(query) = Query::<Citation>::try_from_uri(uri).ok()?;
    let line = query.line.unwrap_or(1);
    if query.path.trim().is_empty() || line == 0 || line as u64 > MAX_SAFE_INTEGER {
        return None;
    }

    let lookup = registry.citation(Some(id), &query.path, line);
    resolve(lookup, Duration::from_secs(15)).await
}

async fn resolve(
    lookup: impl Future<Output = io::Result<Option<Value>>>,
    budget: Duration,
) -> Option<Response> {
    match timeout(budget, lookup).await {
        Ok(Ok(Some(source))) => Some((JSON_HEADERS, Json(source)).into_response()),
        // Preserve the existing handler's error responses and stream support.
        Ok(Ok(None) | Err(_)) => None,
        // Another dispatch here would restart the deadline.
        Err(_) => Some(text(
            StatusCode::GATEWAY_TIMEOUT,
            "Reading this file took too long.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;

    #[tokio::test]
    async fn stalled_read_ends_in_a_gateway_timeout_without_proxy_fallback() {
        let response = resolve(pending(), Duration::ZERO).await.unwrap();

        assert_eq!(response.status(), StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
}
