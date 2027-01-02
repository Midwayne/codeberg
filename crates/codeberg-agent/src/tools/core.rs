//! Shared tool metadata, outcomes, execution context, trait, and deterministic registry.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_llm::ToolDefinition;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::context::ContextStore;
use crate::stream_v1::UiStreamChunk;

/// Declarative descriptor for an executable agent tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl ToolSpec {
    /// Converts this tool descriptor into the normalized `codeberg-llm` definition.
    pub fn to_llm_definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: self.name.clone(),
            description: Some(self.description.clone()),
            input_schema: self.input_schema.clone(),
            cache_control: None,
            strict: None,
        }
    }
}

/// Result returned by executing one tool invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ToolOutcome {
    Ok { output: Value, preliminary: bool },
    Error { code: String, message: String },
}

impl ToolOutcome {
    /// Constructs a final successful outcome.
    pub fn ok(output: Value) -> Self {
        Self::Ok {
            output,
            preliminary: false,
        }
    }

    /// Constructs a structured error outcome with a stable code and actionable message.
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Error {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Returns `true` when the outcome represents a tool error.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error { .. })
    }
}

/// Per-call execution context passed to every `ToolExecutor`.
#[derive(Clone)]
pub struct ToolCallContext {
    pub tool_call_id: String,
    pub project_id: Option<String>,
    pub chat_id: Option<String>,
    pub run_id: Option<String>,
    pub cancel: CancellationToken,
    pub progress_tx: Option<mpsc::Sender<UiStreamChunk>>,
    pub context_store: Option<Arc<ContextStore>>,
}

impl ToolCallContext {
    /// Creates a minimal context with no progress channel or context store.
    pub fn minimal(tool_call_id: impl Into<String>, cancel: CancellationToken) -> Self {
        Self {
            tool_call_id: tool_call_id.into(),
            project_id: None,
            chat_id: None,
            run_id: None,
            cancel,
            progress_tx: None,
            context_store: None,
        }
    }
}

/// Contract implemented by every in-process, web, canvas, MCP, script, browser, or subagent tool.
#[async_trait]
pub trait ToolExecutor: Send + Sync {
    /// Returns the static descriptor for this tool.
    fn spec(&self) -> ToolSpec;

    /// Executes the tool call with validated/parsed JSON arguments.
    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome;
}

/// Deterministic, name-sorted registry of active tools for cache-stable prompt assembly.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn ToolExecutor>>,
}

impl ToolRegistry {
    /// Creates an empty tool registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a tool keyed by its descriptor name.
    pub fn register(&mut self, tool: Arc<dyn ToolExecutor>) {
        let name = tool.spec().name;
        self.tools.insert(name, tool);
    }

    /// Looks up a registered tool executor by exact name.
    pub fn get(&self, name: &str) -> Option<Arc<dyn ToolExecutor>> {
        self.tools.get(name).cloned()
    }

    /// Returns all registered tool names in deterministic lexicographic order.
    pub fn names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// Returns all tool descriptors in deterministic lexicographic order.
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.values().map(|tool| tool.spec()).collect()
    }

    /// Returns all tool definitions formatted for `codeberg-llm` requests.
    pub fn llm_definitions(&self) -> Vec<ToolDefinition> {
        self.tools
            .values()
            .map(|tool| tool.spec().to_llm_definition())
            .collect()
    }

    /// Returns a new registry containing only tools whose names appear in `allowed`.
    pub fn subset(&self, allowed: &[&str]) -> Self {
        let mut filtered = BTreeMap::new();

        for name in allowed {
            if let Some(tool) = self.tools.get(*name) {
                filtered.insert((*name).to_owned(), Arc::clone(tool));
            }
        }

        Self { tools: filtered }
    }

    /// Returns a new registry containing only read-only tools.
    pub fn read_only_subset(&self) -> Self {
        let tools = self
            .tools
            .iter()
            .filter(|(_, tool)| tool.spec().read_only)
            .map(|(name, tool)| (name.clone(), Arc::clone(tool)))
            .collect();

        Self { tools }
    }

    /// Dispatches a tool call by name, returning `unknown_tool` if unregistered.
    pub async fn execute(&self, name: &str, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(tool) = self.tools.get(name).cloned() else {
            return ToolOutcome::error("unknown_tool", format!("Unknown tool: {name}"));
        };

        tool.execute(args, ctx).await
    }
}
