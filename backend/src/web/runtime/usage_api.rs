//! Standalone `/api/settings/usage` JSON and CSV export handler.
use super::http_util::{api_error, map_local_view_error, query_params};
use super::hub::RuntimeHub;
use crate::web::{text, JSON_HEADERS};
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::local_views::metadata::{resolve_usage_csv, resolve_usage_report, UsageQuery};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub(crate) async fn handle_usage(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let page = match params.get("page") {
        None => None,
        Some(raw) => match raw.parse::<u64>() {
            Ok(num) => Some(num),
            Err(_) => {
                return text(
                    StatusCode::BAD_REQUEST,
                    "Choose valid UTC dates within one year and a positive page number.",
                );
            }
        },
    };

    let query = UsageQuery {
        start: params.get("start").cloned(),
        end: params.get("end").cloned(),
        kind: params.get("kind").cloned(),
        page,
    };

    let csv = params.get("format").map(String::as_str) == Some("csv");
    let usage_dir = hub.home.join("usage");
    let failed_writes = hub.failed_usage_writes.load(Ordering::Relaxed);
    let start_label = query.start.clone().unwrap_or_else(|| "usage".to_owned());

    if csv {
        let result =
            tokio::task::spawn_blocking(move || resolve_usage_csv(&usage_dir, &query)).await;
        return match result {
            Ok(Ok(body)) => {
                let disposition =
                    format!("attachment; filename=\"codeberg-usage-{start_label}.csv\"");
                (
                    StatusCode::OK,
                    [
                        (header::CACHE_CONTROL, "no-store".to_owned()),
                        (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
                        (header::CONTENT_DISPOSITION, disposition),
                    ],
                    body,
                )
                    .into_response()
            }
            Ok(Err(err)) => map_local_view_error(err),
            Err(_) => api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "usage_unavailable",
                "Cannot read usage report.",
            ),
        };
    }

    let result = tokio::task::spawn_blocking(move || {
        resolve_usage_report(&usage_dir, &query, failed_writes)
    })
    .await;

    match result {
        Ok(Ok(report)) => (StatusCode::OK, JSON_HEADERS, axum::Json(report)).into_response(),
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
            "Cannot read usage report.",
        ),
    }
}
