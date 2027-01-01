//! `run_script` `ToolExecutor` wiring `ContextStore` spilling, `FileSink`, and MCP gating.

use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde_json::Value;
use tempfile::Builder;

use super::config::{script_timeout, ScriptConfig};
use super::describe::script_tool_spec;
use super::mcp::{is_script_builtin_allowed, ScriptMcpProvider};
use super::process::{run_python, PythonRun};
use super::protocol::ScriptDispatcher;
use super::tool_output::{create_sink, finalize_output};
use crate::context::SPILL_CHARS;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};

/// Native Rust `run_script` executor bridging Python 3 to allowed `ToolRegistry` tools.
pub struct ScriptTool {
    config: ScriptConfig,
    registry: Arc<RwLock<ToolRegistry>>,
    mcp_provider: Option<Arc<dyn ScriptMcpProvider>>,
    spill_limit: usize,
}

impl ScriptTool {
    /// Creates a `run_script` tool backed by a static snapshot of `registry`.
    pub fn new(config: ScriptConfig, registry: ToolRegistry) -> Self {
        Self::with_shared_registry(config, Arc::new(RwLock::new(registry)))
    }

    /// Creates a `run_script` tool backed by a dynamically updated shared registry.
    pub fn with_shared_registry(config: ScriptConfig, registry: Arc<RwLock<ToolRegistry>>) -> Self {
        Self {
            config,
            registry,
            mcp_provider: None,
            spill_limit: SPILL_CHARS,
        }
    }

    /// Attaches a provider supplying loaded read-only or trusted MCP tool names.
    pub fn with_mcp_provider(mut self, provider: Arc<dyn ScriptMcpProvider>) -> Self {
        self.mcp_provider = Some(provider);

        self
    }

    /// Overrides the character threshold after which inline output spills to `ContextStore`.
    pub fn with_spill_limit(mut self, limit: usize) -> Self {
        self.spill_limit = limit;

        self
    }

    async fn resolve_allowed(
        &self,
        snapshot: &ToolRegistry,
        project_key: &str,
        run_id: Option<&str>,
    ) -> BTreeSet<String> {
        let mut allowed: BTreeSet<String> = snapshot
            .specs()
            .into_iter()
            .filter(is_script_builtin_allowed)
            .map(|spec| spec.name)
            .collect();

        if let Some(provider) = &self.mcp_provider {
            for name in provider
                .script_mcp_names_for_scope(project_key, run_id)
                .await
            {
                if snapshot.get(&name).is_some() {
                    allowed.insert(name);
                }
            }
        }

        allowed
    }
}

#[async_trait]
impl ToolExecutor for ScriptTool {
    fn spec(&self) -> ToolSpec {
        script_tool_spec()
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(code) = args
            .get("code")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return ToolOutcome::error(
                "invalid_script_input",
                "code must be a non-empty Python script.",
            );
        };

        let timeout = script_timeout(args.get("timeout_seconds").and_then(Value::as_f64));
        let output_to_file = args
            .get("output_to_file")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let sink = match create_sink(output_to_file, ctx).await {
            Ok(sink) => sink,
            Err(outcome) => return outcome,
        };

        let workdir = match Builder::new().prefix("codeberg-script-").tempdir() {
            Ok(dir) => dir,
            Err(err) => return ToolOutcome::error("script_io_error", err.to_string()),
        };

        let script_path = workdir.path().join("script.py");
        if let Err(err) = tokio::fs::write(&script_path, code).await {
            return ToolOutcome::error("script_io_error", err.to_string());
        }

        let snapshot = self
            .registry
            .read()
            .expect("script registry rwlock poisoned")
            .clone();
        let project_key = ctx.project_id.as_deref().unwrap_or("");
        let allowed = self
            .resolve_allowed(&snapshot, project_key, ctx.run_id.as_deref())
            .await;
        let tool_names: Vec<String> = allowed.iter().cloned().collect();
        let dispatcher = Arc::new(ScriptDispatcher::new(snapshot, allowed, ctx.clone()));

        let run_result = run_python(PythonRun {
            python: self.config.python.clone(),
            script_path,
            tool_names,
            workdir: workdir.path().to_path_buf(),
            timeout,
            cancel: ctx.cancel.clone(),
            dispatcher: Arc::clone(&dispatcher),
            sink,
        })
        .await;

        let result = match run_result {
            Ok(res) => res,
            Err(err) => return ToolOutcome::error(err.code(), err.to_string()),
        };

        finalize_output(result, dispatcher.call_count(), self.spill_limit, ctx).await
    }
}
