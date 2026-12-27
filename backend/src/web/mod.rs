//! Loopback browser traffic is separate from the search API. Only the
//! launcher chooses the private destination, never the HTTP request.
mod assets;
#[cfg(test)]
mod assets_test;
#[cfg(test)]
mod catalog_test;
mod proxy;
#[cfg(test)]
mod tests;

use crate::{Browser, Result};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use codeberg_d::ProjectRegistry;
use serde_json::json;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use tokio::net::TcpListener;

pub async fn bind(mut args: impl Iterator<Item = OsString>) -> Result<Browser> {
    let path = PathBuf::from(args.next().ok_or("missing private web socket")?);
    let port: u16 = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or("missing web port")?
        .parse()?;

    let local_projects = match args.next() {
        None => false,
        Some(flag) if flag == "--local-projects-v1" => true,
        Some(_) => return Err("unexpected web listener option".into()),
    };

    if port == 0 || args.next().is_some() {
        return Err("expected --web-socket-v1 PATH PORT with a nonzero web port".into());
    }

    let parent = path.parent().ok_or("missing private directory")?;
    let info = parent.symlink_metadata()?;
    if !path.is_absolute()
        || path.as_os_str().len() > 103
        || !info.is_dir()
        || info.uid() != rustix::process::geteuid().as_raw()
        || info.mode() & 0o077 != 0
    {
        return Err("use a short absolute socket path in a private directory".into());
    }

    let listener = TcpListener::bind(("127.0.0.1", port)).await?;

    let root = std::env::var_os("CODEBERG_WEB_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);

    Ok(Browser {
        listener,
        router: router(path, port, root),
        local_projects,
    })
}

#[derive(Clone)]
struct Endpoint {
    socket: PathBuf,
    hosts: [String; 2],
    root: Option<PathBuf>,
}

fn router(socket: PathBuf, port: u16, root: Option<PathBuf>) -> Router {
    Router::new().fallback(forward).with_state(Endpoint {
        socket,
        root,
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
    })
}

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

    if let Some(response) = projects(&mut request).await {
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

async fn projects(request: &mut Request) -> Option<Response> {
    const GENERATION: &str = "x-codeberg-catalog-generation";

    request.headers_mut().remove(GENERATION);
    let registry = request.extensions().get::<ProjectRegistry>()?.clone();
    let generation = registry.generation();
    request.headers_mut().insert(GENERATION, generation.into());

    if request.method() != Method::GET || request.uri().path() != "/api/projects" {
        return None;
    }

    tokio::task::spawn_blocking(move || {
        let view = registry.browser_catalog()?;
        let headers = [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
        ];

        Some((headers, Json(view)).into_response())
    })
    .await
    .ok()?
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
