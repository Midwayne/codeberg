//! In-process `CodeSearchBackend` acquisition from `ProjectRegistry`.

use std::sync::Arc;

use codeberg_agent::CodeSearchError;

use super::{ProjectRegistry, PROJECT_NOT_FOUND};
use crate::api::in_process::{to_search_error, InProcessBackend};
use crate::sync::lock;

impl ProjectRegistry {
    /// Acquires the live in-process `CodeSearchBackend` and `ProjectLease` for a project.
    ///
    /// Lazily initializes the project's index and router if needed, with zero loopback HTTP.
    pub async fn code_search_backend(
        &self,
        selected: Option<&str>,
    ) -> Result<InProcessBackend, CodeSearchError> {
        let (target, lease) = {
            let mut manager = lock(&self.manager);
            let key = selected.unwrap_or(&manager.data.default_id);

            if key.is_empty() {
                return Err(to_search_error(
                    PROJECT_NOT_FOUND.with("add a project first"),
                ));
            }

            let project = manager.project(key).map_err(to_search_error)?.clone();
            let target = manager.target(project);
            let lease = target.lease();

            (target, lease)
        };

        let (_, backend) = target.active().await.map_err(to_search_error)?;

        Ok(InProcessBackend::from_backend(
            Arc::clone(backend),
            Some(lease),
        ))
    }
}
