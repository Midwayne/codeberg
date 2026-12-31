//! A single, fixed-destination commit service on a private Unix socket.
//! The agent validates the selection and supplies the exact bytes to publish.
use super::error;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use axum::Router;
use codeberg_d::settings_file::{Destination, LIMIT};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::net::UnixListener;
use tokio::sync::watch;

pub(crate) struct Writer {
    listener: UnixListener,
    app: Router,
}

impl Writer {
    pub(super) fn bind(directory: &Path, home: &Path) -> std::io::Result<Self> {
        Ok(Self {
            listener: UnixListener::bind(directory.join("m.sock"))?,
            app: router(home),
        })
    }
}

pub(crate) async fn serve(
    writer: Option<Writer>,
    mut stopped: watch::Receiver<()>,
) -> std::io::Result<()> {
    if let Some(writer) = writer {
        axum::serve(writer.listener, writer.app)
            .with_graceful_shutdown(async move {
                let _ = stopped.changed().await;
            })
            .await?;
    }

    Ok(())
}

#[derive(Clone)]
struct Store {
    home: PathBuf,
    gate: Arc<Mutex<()>>,
}

pub(super) fn router(home: &Path) -> Router {
    Router::new()
        .route("/model-settings", put(save))
        .layer(DefaultBodyLimit::max(LIMIT as usize))
        .with_state(Store {
            home: home.to_owned(),
            gate: Arc::default(),
        })
}

async fn save(State(store): State<Store>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(prior) = headers.get("x-codeberg-prior").cloned() else {
        return error(
            StatusCode::BAD_REQUEST,
            "missing_revision",
            "Reload model settings.",
        );
    };

    let result = tokio::task::spawn_blocking(move || {
        if !is_document(&body) {
            return Err(Failure::Invalid);
        }

        // Keep the lock inside the blocking task, even if the client disconnects.
        let _guard = store.gate.lock().map_err(|_| Failure::Storage)?;
        commit(&store.home, prior.as_bytes(), &body)
    })
    .await
    .unwrap_or(Err(Failure::Storage));

    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(Failure::Invalid) => error(
            StatusCode::BAD_REQUEST,
            "invalid_settings",
            "Check model settings.",
        ),
        Err(Failure::Changed) => error(
            StatusCode::CONFLICT,
            "settings_changed",
            "Reload model settings before saving.",
        ),
        Err(Failure::Storage) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "settings_storage",
            "Check storage and reload model settings before retrying.",
        ),
    }
}

enum Failure {
    Invalid,
    Changed,
    Storage,
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}

fn is_document(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|document| document.is_object())
}

fn commit(home: &Path, prior: &[u8], body: &[u8]) -> Result<(), Failure> {
    let published = Destination::Models.publish_if(home, body, |current| match current {
        Some(bytes) => {
            is_document(bytes) && format!("{:x}", Sha256::digest(bytes)).as_bytes() == prior
        }
        None => prior == b"missing",
    })?;

    if !published {
        return Err(Failure::Changed);
    }

    Ok(())
}
