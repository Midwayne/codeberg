//! Internal effects for a single Tools owner. Only the disposable replay selects this adapter.
use super::{Controls, SettingsError};
use crate::control_client::request_once;
use crate::managed_search::{Operation, PublicStatus, SearchBridge};
use axum::body::Body;
use hyper::{header::HOST, Request};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::net::UnixStream;
use tokio::time::timeout;

// Node escalates worker shutdown after five seconds. Allow time for cleanup too.
const CANCEL_LIMIT: Duration = Duration::from_secs(10);

pub struct PrivateControls {
    socket: PathBuf,
    search: Option<SearchBridge>,
}

impl PrivateControls {
    pub fn new(private_directory: &Path, search: Option<SearchBridge>) -> Self {
        Self {
            socket: private_directory.join("c.sock"),
            search,
        }
    }

    async fn cancel(&self) -> Result<u16, Box<dyn std::error::Error + Send + Sync>> {
        let stream = UnixStream::connect(&self.socket).await?;
        let request = Request::post("/cancel")
            .header(HOST, "localhost")
            .body(Body::empty())?;

        Ok(request_once(stream, request).await?.code)
    }
}

impl Controls for PrivateControls {
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        match timeout(CANCEL_LIMIT, self.cancel()).await {
            Ok(Ok(204)) => Ok(()),
            _ => Err(SettingsError::CancellationUnconfirmed),
        }
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        Some(self.search.as_ref()?.request(operation).await)
    }
}
