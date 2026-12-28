//! Loopback browser traffic is separate from the search API. Only the
//! launcher chooses the private destination, never the HTTP request.
mod assets;
#[cfg(test)]
mod assets_test;
#[cfg(test)]
mod catalog_test;
mod models;
#[cfg(test)]
mod models_test;
mod projects;
mod proxy;
mod setup;
#[cfg(test)]
mod setup_test;
#[cfg(test)]
mod status_test;
#[cfg(test)]
mod tests;

use crate::{Browser, Result};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::json;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use tokio::net::TcpListener;

const JSON_HEADERS: [(HeaderName, &str); 2] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::CONTENT_TYPE, "application/json; charset=utf-8"),
];

pub async fn bind(mut args: impl Iterator<Item = OsString>, home: &Path) -> Result<Browser> {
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

    let mut empty_setup = false;
    let mut catalog = false;
    for flag in args {
        match flag.to_str() {
            Some("--empty-setup-v1") if local_projects && !empty_setup => empty_setup = true,
            Some("--model-catalog-v1") if local_projects && !catalog => catalog = true,
            _ => return Err("unexpected setup option".into()),
        }
    }

    if port == 0 {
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

    let snapshot = parent.join("models-v1.json");
    let mut router = router(path, port, root);
    if catalog {
        router = router.layer(axum::Extension(models::CatalogFiles {
            home: home.to_owned(),
            snapshot,
        }));
    }

    if empty_setup {
        router = router.layer(axum::Extension(setup::EmptySetup(home.to_owned())));
    }

    Ok(Browser {
        listener,
        router,
        local_projects,
    })
}

#[derive(Clone)]
struct Endpoint {
    socket: PathBuf,
    hosts: [String; 2],
    root: Option<PathBuf>,
    deletions: projects::Deletions,
}

fn router(socket: PathBuf, port: u16, root: Option<PathBuf>) -> Router {
    Router::new().fallback(forward).with_state(Endpoint {
        socket,
        root,
        deletions: projects::Deletions::default(),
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

    if request.method() == Method::GET && path == "/api/setup" {
        if let Some(setup) = request.extensions().get::<setup::EmptySetup>().cloned() {
            if let Some(response) = setup.response().await {
                return response;
            }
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
