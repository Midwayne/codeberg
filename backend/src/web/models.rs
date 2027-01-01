//! The agent publishes normalized defaults once per private socket directory.
//! Only use those defaults while their exact source still matches.
use super::JSON_HEADERS;
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::settings_file::read;
use codeberg_d::ModelCatalog;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(Clone)]
pub(super) struct CatalogFiles {
    pub home: PathBuf,
    pub snapshot: PathBuf,
}

#[derive(Deserialize)]
struct Snapshot {
    // A missing field is invalid. Only an explicit null means no YAML.
    source: Value,
    defaults: ModelCatalog,
}

impl CatalogFiles {
    pub async fn response(self, setup: bool) -> Option<Response> {
        tokio::task::spawn_blocking(move || {
            let bytes = read(&self.snapshot).ok().flatten()?;
            let snapshot: Snapshot = serde_json::from_slice(&bytes).ok()?;
            let yaml = read(&self.home.join("models.yml")).ok()?;
            if !matches_source(&snapshot.source, yaml) {
                return None;
            }

            let choices = match read(&self.home.join("model-settings.json")).ok()? {
                Some(bytes) => serde_json::from_slice(&bytes).ok()?,
                None => Value::Null,
            };

            let value = if setup {
                json!({ "ready": true })
            } else {
                snapshot.defaults.resolve(&choices)
            };

            Some((JSON_HEADERS, Json(value)).into_response())
        })
        .await
        .ok()?
    }
}

fn matches_source(source: &Value, bytes: Option<Vec<u8>>) -> bool {
    match bytes {
        Some(bytes) => *source == format!("{:x}", Sha256::digest(bytes)),
        None => source.is_null(),
    }
}
