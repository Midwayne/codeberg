use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Installed only when the launcher rules out a default model.
#[derive(Clone)]
pub(super) struct EmptySetup(pub PathBuf);

impl EmptySetup {
    pub async fn response(&self) -> Option<Response> {
        // Never hide a malformed file, dangling link or permission error.
        for name in ["models.yml", "model-settings.json"] {
            let result = tokio::fs::symlink_metadata(self.0.join(name)).await;
            if !matches!(result, Err(error) if error.kind() == ErrorKind::NotFound) {
                return None;
            }
        }

        let status = json!({
            "ready": false,
            "reason": "no-model",
            "detail": "models.yml contains no providers available with the current credentials",
            "providers": [],
        });

        Some((super::JSON_HEADERS, Json(status)).into_response())
    }
}
