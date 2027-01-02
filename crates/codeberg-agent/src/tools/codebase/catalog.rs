//! Generic `ToolExecutor` wrappers for every advertised `CodeSearchBackend` tool.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use super::spill::present_result;
use super::timeout::run_with_timeout;
use crate::tools::codebase_trait::{CodeSearchBackend, CodeSearchResult};
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

/// Tools omitted from the direct catalog because higher-level tools wrap them.
const HIDDEN_BACKEND_TOOLS: &[&str] = &["search"];

/// Callback notified whenever a raw backend tool call succeeds.
pub type ToolResultSink = Arc<dyn Fn(&str, &Value) + Send + Sync>;

/// Adapts one advertised `CodeSearchBackend` tool into a `ToolExecutor`.
pub struct BackendToolExecutor {
    backend: Arc<dyn CodeSearchBackend>,
    spec: ToolSpec,
    spill_enabled: bool,
    timeout: Option<Duration>,
    on_result: Option<ToolResultSink>,
}

impl BackendToolExecutor {
    /// Creates an executor wrapping `spec` on `backend`.
    pub fn new(
        backend: Arc<dyn CodeSearchBackend>,
        spec: ToolSpec,
        spill_enabled: bool,
        timeout: Option<Duration>,
        on_result: Option<ToolResultSink>,
    ) -> Self {
        Self {
            backend,
            spec,
            spill_enabled,
            timeout,
            on_result,
        }
    }
}

#[async_trait]
impl ToolExecutor for BackendToolExecutor {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let name = self.spec.name.clone();
        let backend = Arc::clone(&self.backend);
        let on_result = self.on_result.clone();
        let spill_enabled = self.spill_enabled;
        let call_args = args.clone();

        run_with_timeout(
            &self.spec.name,
            self.timeout,
            &ctx.cancel,
            move |cancel| async move {
                let result = match backend.call_tool(&name, call_args.clone(), cancel).await {
                    Ok(res) => res,
                    Err(err) => return ToolOutcome::error(err.code, err.message),
                };

                if let Some(sink) = on_result {
                    let raw = match &result {
                        CodeSearchResult::Value(val) | CodeSearchResult::Spill(val) => val,
                    };
                    sink(&name, raw);
                }

                present_result(&name, &call_args, result, ctx, spill_enabled, None).await
            },
        )
        .await
    }
}

/// Builds `ToolExecutor`s for all non-hidden catalog tools advertised by `backend`.
pub fn build_catalog_tools(
    backend: Arc<dyn CodeSearchBackend>,
    specs: &[ToolSpec],
    spill_names: &[String],
    timeout: Option<Duration>,
    on_result: Option<ToolResultSink>,
) -> Vec<Arc<dyn ToolExecutor>> {
    let spill_set: HashSet<&str> = spill_names.iter().map(String::as_str).collect();
    let mut executors: Vec<Arc<dyn ToolExecutor>> = Vec::new();

    for spec in specs {
        if HIDDEN_BACKEND_TOOLS.contains(&spec.name.as_str()) {
            continue;
        }

        let spill_enabled = spill_set.contains(spec.name.as_str());

        executors.push(Arc::new(BackendToolExecutor::new(
            Arc::clone(&backend),
            spec.clone(),
            spill_enabled,
            timeout,
            on_result.clone(),
        )));
    }

    executors
}
