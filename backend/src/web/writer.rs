//! A single, fixed-destination commit service on a private Unix socket.
//! The agent validates the selection and supplies the exact bytes to publish.
use super::{error, files};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use axum::Router;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;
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
        .layer(DefaultBodyLimit::max(files::LIMIT as usize))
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
    let path = home.join("model-settings.json");
    let mut temp = NamedTempFile::new_in(home)?;
    temp.write_all(body)?;
    temp.as_file().sync_all()?;

    let unchanged = match files::read(&path)? {
        Some(bytes) => {
            is_document(&bytes) && format!("{:x}", Sha256::digest(bytes)).as_bytes() == prior
        }
        None => prior == b"missing",
    };
    if !unchanged {
        return Err(Failure::Changed);
    }

    temp.persist(path).map_err(|error| error.error)?;
    File::open(home)?.sync_all()?;
    Ok(())
}
