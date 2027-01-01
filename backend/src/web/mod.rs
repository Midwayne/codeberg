//! Loopback browser traffic is separate from the search API. Only the
//! launcher chooses the private destination, never the HTTP request.
mod assets;
#[cfg(all(test, unix))]
mod assets_test;
mod bind;
#[cfg(all(test, unix))]
mod catalog_test;
#[cfg(unix)]
mod commands;
#[cfg(unix)]
mod models;
#[cfg(all(test, unix))]
mod models_test;
pub(crate) mod private;
#[cfg(unix)]
mod projects;
#[cfg(unix)]
mod proxy;
pub(crate) mod runtime;
#[cfg(unix)]
mod setup;
#[cfg(all(test, unix))]
mod setup_test;
#[cfg(unix)]
mod source;
#[cfg(all(test, unix))]
mod status_test;
#[cfg(all(test, unix))]
mod tests;
#[cfg(unix)]
mod tools;
mod update;
#[cfg(unix)]
mod writer;
#[cfg(all(test, unix))]
mod writer_test;

#[cfg(unix)]
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
#[cfg(unix)]
use axum::{http::Method, Router};
#[cfg(unix)]
pub use bind::bind;
pub use bind::bind_standalone;
use serde_json::json;
#[cfg(unix)]
use std::path::PathBuf;

const JSON_HEADERS: [(HeaderName, &str); 2] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::CONTENT_TYPE, "application/json; charset=utf-8"),
];

#[cfg(unix)]
#[derive(Clone)]
struct Endpoint {
    socket: PathBuf,
    hosts: [String; 2],
    root: Option<PathBuf>,
    deletions: projects::Deletions,
}

#[cfg(unix)]
fn router(socket: PathBuf, port: u16, root: Option<PathBuf>) -> Router {
    Router::new().fallback(forward).with_state(Endpoint {
        socket,
        root,
        deletions: projects::Deletions::default(),
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
    })
}

#[cfg(unix)]
async fn forward(State(endpoint): State<Endpoint>, mut request: Request) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());

    if !endpoint
        .hosts
        .iter()
        .any(|name| Some(name.as_str()) == host)
        || headers.get_all(header::HOST).iter().count() != 1
        || request.uri().authority().is_some()
        || request.method() == Method::CONNECT
        || headers.contains_key(header::UPGRADE)
        || !valid_connection(headers)
    {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_web_request",
            "Open the local Codeberg URL in your browser.",
        );
    }

    let path = request.uri().path();
    if request.method() == Method::GET && !path.starts_with("/api/") {
        if let Some(root) = endpoint.root {
            if let Some(response) = assets::serve(root, path).await {
                return response;
            }
        }
    }

    if request.method() == Method::GET && path == "/api/setup" {
        if let Some(setup) = request.extensions().get::<setup::EmptySetup>().cloned() {
            if let Some(response) = setup.response().await {
                return response;
            }
        }
    }

    if path == "/api/settings/tools" {
        if let (Some(tools), Some(host)) = (
            request.extensions().get::<tools::BrowserTools>().cloned(),
            host,
        ) {
            if tools.accepts(request.method()) {
                let allowed = same_origin(headers, host);
                return tools.response(request, allowed).await;
            }
        }
    }

    if let (Some(updates), Some(host)) = (
        request
            .extensions()
            .get::<update::BrowserUpdates>()
            .cloned(),
        host,
    ) {
        if let Some(action) = updates.action(path) {
            let allowed = same_origin(headers, host);
            return updates.response(action, request, allowed).await;
        }
    }

    let _deletion = endpoint.deletions.track(&request);
    if let Some(response) = projects::route(&mut request, &endpoint.deletions).await {
        return response;
    }

    // Preserve Host, Origin and project headers for Node's route-specific
    // authorization and error responses. Never retry a potentially sent write.
    match proxy::send(&endpoint.socket, request).await {
        Ok(response) => response,
        Err(()) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "web_unavailable",
            "Check the web server and reload before retrying.",
        ),
    }
}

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
