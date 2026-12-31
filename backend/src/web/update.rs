use super::JSON_HEADERS;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::update_bridge::UpdateBridge;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::timeout;

#[derive(Clone)]
pub(super) struct StatusReader(Arc<UpdateBridge>);

impl StatusReader {
    /// A failed handoff aborts startup. Do not hold Tokio shutdown on an unfinished stdin read.
    pub async fn receive() -> crate::Result<Self> {
        let (sender, receiver) = oneshot::channel();
        std::thread::Builder::new().spawn(move || {
            let _ = sender.send(UpdateBridge::read(std::io::stdin().lock()));
        })?;

        let bridge = timeout(Duration::from_secs(5), receiver)
            .await
            .map_err(|_| "update handoff timed out")?
            .map_err(|_| "update handoff interrupted")??;

        Ok(Self(Arc::new(bridge)))
    }

    pub async fn response(&self, method: &Method, headers: &HeaderMap, host: &str) -> Response {
        if !same_origin(headers, host) {
            return (
                StatusCode::FORBIDDEN,
                "Cross-origin update requests are not allowed.",
            )
                .into_response();
        }

        if method != Method::GET {
            return (
                StatusCode::METHOD_NOT_ALLOWED,
                [(header::CACHE_CONTROL, "no-store")],
                "method not allowed",
            )
                .into_response();
        }

        let response = self.0.status().await;
        let status =
            StatusCode::from_u16(response.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
        (status, JSON_HEADERS, Json(response.body)).into_response()
    }
}

fn same_origin(headers: &HeaderMap, host: &str) -> bool {
    let mut values = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = values.next() else {
        return true;
    };

    values.next().is_none()
        && (origin.is_empty()
            || origin == format!("http://{host}").as_str()
            || origin == format!("https://{host}").as_str())
}
