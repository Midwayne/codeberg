//! Loopback browser listener serving the standalone Rust runtime and UI assets.
mod assets;
#[cfg(test)]
mod assets_test;
mod bind;
pub(crate) mod runtime;
mod update;

use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
pub use bind::bind_standalone;
use serde_json::json;

const JSON_HEADERS: [(HeaderName, &str); 2] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::CONTENT_TYPE, "application/json; charset=utf-8"),
];

fn valid_connection(headers: &HeaderMap) -> bool {
    headers.get_all(header::CONNECTION).iter().all(|value| {
        value.to_str().is_ok_and(|text| {
            text.split(',').all(|item| {
                let token = item.trim();
                token.eq_ignore_ascii_case("keep-alive") || token.eq_ignore_ascii_case("close")
            })
        })
    })
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "code": code, "message": message })),
    )
        .into_response()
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

fn accepts_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"application/json"))
}

fn text(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        message.to_owned(),
    )
        .into_response()
}
