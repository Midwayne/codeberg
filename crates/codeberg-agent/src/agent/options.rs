//! Configuration options for `AgentLoop` and individual turns.

use std::sync::Arc;
use std::time::Duration;

use codeberg_llm::{LlmProvider, ModelPricing, ModelTarget, ModelTier, ReasoningEffort};

use crate::agent::liveness::ModelLiveness;
use crate::budget::{ContextRequestReport, ModelProfile};
use crate::context::ContextStore;
use crate::hooks::PromptHook;
use crate::proactive::{ProactiveConfig, ProactiveTracker};
use crate::prompts::RecallOptions;
use crate::tools::ToolSpec;

/// Callback filtering the active tool specifications exposed on each model step.
pub type ActiveToolsFilter = Arc<dyn Fn(&[ToolSpec]) -> Vec<ToolSpec> + Send + Sync>;

/// Callback receiving a `ContextRequestReport` after each completed model step.
pub type ContextReportHook = Arc<dyn Fn(ContextRequestReport) + Send + Sync>;

/// Default maximum number of tool calls executed concurrently within one step.
pub const DEFAULT_MAX_TOOL_CONCURRENCY: usize = 8;

/// Default foreground tool execution timeout matching `agent/src/core/tools/timeout.ts`.
pub const DEFAULT_TOOL_TIMEOUT_MS: u64 = 600_000;

/// Default top-k limit for semantic search callers.
pub const DEFAULT_SEARCH_K: usize = 8;

/// Configuration governing model selection, limits, caching, and context storage.
pub struct AgentLoopConfig {
    pub target: ModelTarget,
    pub model_spec: String,
    pub profile: ModelProfile,
    pub tier: Option<ModelTier>,
    pub pricing: Option<ModelPricing>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f64>,
    pub summary_provider: Option<Arc<dyn LlmProvider>>,
    pub summary_target: Option<ModelTarget>,
    pub summary_profile: Option<ModelProfile>,
    pub context_store: Option<Arc<ContextStore>>,
    pub tool_output_limit: Option<usize>,
    pub tool_timeout: Option<Duration>,
    pub max_tool_concurrency: usize,
    pub max_steps: Option<usize>,
    pub liveness: ModelLiveness,
    pub proactive: Option<ProactiveConfig>,
    pub proactive_tracker: Option<ProactiveTracker>,
    pub learning: RecallOptions,
    pub prompt_hooks: Vec<Arc<dyn PromptHook>>,
    pub emit_start_and_finish: bool,
    pub cache_key_seed: Option<String>,
    pub active_tools_filter: Option<ActiveToolsFilter>,
    pub on_context_report: Option<ContextReportHook>,
}

impl AgentLoopConfig {
    /// Creates a config with sensible production defaults for `target` and `profile`.
    pub fn new(target: ModelTarget, model_spec: impl Into<String>, profile: ModelProfile) -> Self {
        Self {
            target,
            model_spec: model_spec.into(),
            profile,
            tier: None,
            pricing: None,
            reasoning_effort: None,
            max_output_tokens: None,
            temperature: None,
            summary_provider: None,
            summary_target: None,
            summary_profile: None,
            context_store: None,
            tool_output_limit: None,
            tool_timeout: Some(Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS)),
            max_tool_concurrency: DEFAULT_MAX_TOOL_CONCURRENCY,
            max_steps: None,
            liveness: ModelLiveness::default(),
            proactive: None,
            proactive_tracker: None,
            learning: RecallOptions::ALL,
            prompt_hooks: Vec::new(),
            emit_start_and_finish: true,
            cache_key_seed: None,
            active_tools_filter: None,
            on_context_report: None,
        }
    }
}

/// Per-turn metadata and prompt sections supplied to `AgentLoop::run_turn`.
#[derive(Debug, Clone, Default)]
pub struct TurnOptions {
    pub message_id: Option<String>,
    pub project_id: Option<String>,
    pub chat_id: Option<String>,
    pub run_id: Option<String>,
    pub stable_system: String,
    pub dynamic_system: String,
}

/// Parses `CODEBERG_TOOL_TIMEOUT_MS`, returning `None` when explicitly set to `0`.
pub fn tool_timeout_from_env<F>(env: F) -> Option<Duration>
where
    F: Fn(&str) -> Option<String>,
{
    let Some(raw) = env("CODEBERG_TOOL_TIMEOUT_MS") else {
        return Some(Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS));
    };

    let trimmed = raw.trim();

    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Some(Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS));
    }

    let Ok(ms) = trimmed.parse::<u64>() else {
        return Some(Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS));
    };

    if ms == 0 {
        None
    } else {
        Some(Duration::from_millis(ms))
    }
}
