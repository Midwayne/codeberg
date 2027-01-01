//! In-process `CodeSearchBackend` directly over `api::Backend` (zero loopback HTTP).

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_agent::{
    CodeSearchBackend, CodeSearchCatalog, CodeSearchError, CodeSearchResult, ToolSpec,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{batch, build_backend, spill, string, Backend, Error, INTERNAL, INVALID};
use crate::embeddings::WorkerConfig;
use crate::projects::ProjectLease;

/// Direct in-process handle implementing `codeberg_agent::CodeSearchBackend` without TCP/HTTP.
#[derive(Clone)]
pub struct InProcessBackend {
    backend: Arc<Backend>,
    lease: Option<ProjectLease>,
}

impl InProcessBackend {
    /// Opens a standalone in-process backend for keyed roots (`key\tpath` lines).
    pub fn open(
        config: &str,
        worker: Option<WorkerConfig>,
        parsed_path: Option<PathBuf>,
    ) -> io::Result<Self> {
        let backend = build_backend(config, worker, parsed_path)?;

        Ok(Self {
            backend,
            lease: None,
        })
    }

    pub(crate) fn from_backend(backend: Arc<Backend>, lease: Option<ProjectLease>) -> Self {
        Self { backend, lease }
    }
}

impl Backend {
    fn catalog(&self) -> CodeSearchCatalog {
        let tools = self
            .tools
            .iter()
            .map(|entry| ToolSpec {
                name: string(entry, "name").to_owned(),
                description: string(entry, "description").to_owned(),
                input_schema: entry.get("schema").cloned().unwrap_or_else(|| json!({})),
                read_only: true,
                title: None,
            })
            .collect();

        CodeSearchCatalog {
            tools,
            batch_names: batch::LOOKUPS.iter().map(|s| (*s).to_owned()).collect(),
            spill_names: spill::TOOLS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

#[async_trait]
impl CodeSearchBackend for InProcessBackend {
    async fn list_tools(&self) -> Result<CodeSearchCatalog, CodeSearchError> {
        Ok(self.backend.catalog())
    }

    async fn health(&self) -> Result<Value, CodeSearchError> {
        let backend = Arc::clone(&self.backend);
        let lease = self.lease.clone();

        tokio::task::spawn_blocking(move || {
            let _lease = lease;

            backend.health_value()
        })
        .await
        .map_err(|_| to_search_error(INTERNAL))
    }

    async fn call_tool(
        &self,
        name: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<CodeSearchResult, CodeSearchError> {
        if cancel.is_cancelled() {
            return Err(cancelled_error());
        }

        let request = json!({ "name": name, "args": args });
        let backend = Arc::clone(&self.backend);
        let lease = self.lease.clone();

        tokio::task::spawn_blocking(move || {
            let _lease = lease;

            if cancel.is_cancelled() {
                return Err(cancelled_error());
            }

            let result = backend
                .run(&request, None, Some(&cancel))
                .map_err(to_search_error)?;

            if let Some(spilled) = spill::prepare(&request, &result) {
                return Ok(CodeSearchResult::Spill(spilled));
            }

            Ok(CodeSearchResult::Value(result))
        })
        .await
        .map_err(|_| to_search_error(INTERNAL))?
    }

    async fn call_batch(
        &self,
        calls: Vec<(String, Value)>,
        cancel: CancellationToken,
    ) -> Result<Vec<Result<Value, CodeSearchError>>, CodeSearchError> {
        if !(1..=8).contains(&calls.len()) {
            return Err(to_search_error(
                INVALID.with("provide one to eight lookup calls"),
            ));
        }

        if cancel.is_cancelled() {
            return Err(cancelled_error());
        }

        let backend = Arc::clone(&self.backend);
        let lease = self.lease.clone();

        tokio::task::spawn_blocking(move || {
            let _lease = lease;
            let snapshot = backend.index.snapshot();
            let mut results: Vec<Result<Value, CodeSearchError>> = Vec::with_capacity(calls.len());

            for (index, call) in calls.iter().enumerate() {
                if let Some(previous) = calls[..index].iter().position(|item| item == call) {
                    results.push(results[previous].clone());
                    continue;
                }

                if cancel.is_cancelled() {
                    results.push(Err(cancelled_error()));
                    continue;
                }

                let outcome = if batch::LOOKUPS.contains(&call.0.as_str()) {
                    let request = json!({ "name": call.0, "args": call.1 });

                    backend
                        .run(&request, Some(&snapshot), Some(&cancel))
                        .map_err(to_search_error)
                } else {
                    Err(to_search_error(INVALID.with(
                        "use call_tool for tools outside the batch catalogue",
                    )))
                };

                results.push(outcome);
            }

            Ok(results)
        })
        .await
        .map_err(|_| to_search_error(INTERNAL))?
    }
}

pub(crate) fn to_search_error(error: Error) -> CodeSearchError {
    CodeSearchError::new(error.status(), error.code(), error.message())
}

fn cancelled_error() -> CodeSearchError {
    CodeSearchError::new(499, "CANCELLED", "tool call cancelled")
}
