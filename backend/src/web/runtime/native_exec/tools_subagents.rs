//! Browser tool wiring, subagent usage recording, and decision usage/default wrappers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_agent::decisions::{DecisionUsageRecord, DecisionUsageSink};
use codeberg_agent::subagents::{
    DriverOutput, DriverRequest, LlmSubagentDriver, StepDriver, SubagentError,
    SubagentProgressHandle,
};
use codeberg_agent::tools::browser::{
    browser_enabled, browser_headless_enabled, browser_tools, browser_vision_enabled,
    BrowserConfig, BrowserUsage, BrowserUsageSink,
};
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_llm::{estimate_cost_usd, ModelInput, ModelPricing, TokenUsage};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::provider::ResolvedModel;
use super::usage::{build_usage_metric, record_usage};
use crate::web::runtime::controls::BrowserHub;

const BROWSER_FORWARD_ENV: [&str; 22] = [
    "PATH",
    "HOME",
    "USERPROFILE",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "UV_CACHE_DIR",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GOOGLE_GENERATIVE_AI_API_KEY",
    "GEMINI_API_KEY",
];

/// Resolves an env key overlaying `tools_env` over `std::env::var`.
pub(crate) fn merged_env(tools_env: &BTreeMap<&'static str, String>, key: &str) -> Option<String> {
    if let Some(value) = tools_env.get(key) {
        return Some(value.clone());
    }

    std::env::var(key).ok()
}

/// Registers Browser Use tools wired through `BrowserHub` when `CODEBERG_BROWSER_USE` is enabled.
#[allow(clippy::too_many_arguments)]
pub(crate) fn register_browser_tools(
    registry: &mut ToolRegistry,
    browsers: &Arc<BrowserHub>,
    home: &Path,
    project_id: &str,
    chat_id: &str,
    resolved: &ResolvedModel,
    tools_env: &BTreeMap<&'static str, String>,
    failed_usage_writes: &Arc<AtomicU64>,
) {
    let lookup = |key: &str| merged_env(tools_env, key);

    if !browser_enabled(lookup) {
        return;
    }

    let has_vision = resolved.inputs.contains(&ModelInput::Vision);
    let mut cfg = BrowserConfig::new(&resolved.target.provider, &resolved.target.model)
        .with_enabled(true)
        .with_vision(browser_vision_enabled(lookup))
        .with_has_vision(has_vision)
        .with_headless(browser_headless_enabled(lookup))
        .with_settings_path(home.join("tool-settings.json"))
        .with_usage_sink(Arc::new(UsageLedgerBrowserSink {
            usage_dir: home.join("usage"),
            project_id: project_id.to_owned(),
            chat_id: chat_id.to_owned(),
            model_key: resolved.model_key.clone(),
            failed_usage_writes: Arc::clone(failed_usage_writes),
        }));
    cfg.default_project_id = project_id.to_owned();
    cfg.default_chat_id = chat_id.to_owned();

    for key in BROWSER_FORWARD_ENV {
        if let Some(value) = lookup(key) {
            cfg = cfg.with_env_var(key, value);
        }
    }

    for (key, value) in std::env::vars() {
        if key.starts_with("CODEBERG_BROWSER_") {
            cfg = cfg.with_env_var(key, value);
        }
    }

    for (key, value) in tools_env {
        if key.starts_with("CODEBERG_BROWSER_") {
            cfg = cfg.with_env_var(*key, value.clone());
        }
    }

    let supervisor = browsers.get_or_create(project_id, chat_id, &resolved.model_key, cfg);

    for tool in browser_tools(supervisor) {
        registry.register(tool);
    }
}

pub(crate) struct UsageLedgerBrowserSink {
    pub(crate) usage_dir: PathBuf,
    pub(crate) project_id: String,
    pub(crate) chat_id: String,
    pub(crate) model_key: String,
    pub(crate) failed_usage_writes: Arc<AtomicU64>,
}

#[async_trait]
impl BrowserUsageSink for UsageLedgerBrowserSink {
    async fn record(&self, model: &str, usage: BrowserUsage) {
        let tokens = TokenUsage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            reasoning_tokens: 0,
        };
        let metric = build_usage_metric(
            "browser",
            Some(&self.project_id),
            Some(&self.chat_id),
            None,
            &self.model_key,
            model,
            &tokens,
            None,
        );
        record_usage(&self.usage_dir, metric, &self.failed_usage_writes);
    }
}

/// Subagent `StepDriver` decorator recording subagent token usage into `<home>/usage`.
pub(crate) struct UsageRecordingSubagentDriver {
    inner: LlmSubagentDriver,
    usage_dir: PathBuf,
    model_key: String,
    model_spec: String,
    pricing: Option<ModelPricing>,
    failed_usage_writes: Arc<AtomicU64>,
}

impl UsageRecordingSubagentDriver {
    pub(crate) fn new(
        inner: LlmSubagentDriver,
        usage_dir: PathBuf,
        model_key: String,
        model_spec: String,
        pricing: Option<ModelPricing>,
        failed_usage_writes: Arc<AtomicU64>,
    ) -> Self {
        Self {
            inner,
            usage_dir,
            model_key,
            model_spec,
            pricing,
            failed_usage_writes,
        }
    }
}

#[async_trait]
impl StepDriver for UsageRecordingSubagentDriver {
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError> {
        let project_id = req.tool_ctx.project_id.clone();
        let chat_id = req.tool_ctx.chat_id.clone();
        let run_id = req.tool_ctx.run_id.clone();
        let output = self.inner.run(req, progress, cancel).await?;

        let tokens = TokenUsage {
            input_tokens: output.usage.input_tokens,
            output_tokens: output.usage.output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            reasoning_tokens: 0,
        };

        if tokens.input_tokens > 0 || tokens.output_tokens > 0 {
            let cost = self
                .pricing
                .as_ref()
                .and_then(|pricing| estimate_cost_usd(&tokens, pricing));
            let metric = build_usage_metric(
                "chat",
                project_id.as_deref(),
                chat_id.as_deref(),
                run_id.as_deref(),
                &self.model_key,
                &self.model_spec,
                &tokens,
                cost,
            );
            record_usage(&self.usage_dir, metric, &self.failed_usage_writes);
        }

        Ok(output)
    }
}

/// Persists decision-model token usage under `kind: "decisions"`.
pub(crate) struct UsageLedgerDecisionSink {
    pub usage_dir: PathBuf,
    pub failed_usage_writes: Arc<AtomicU64>,
}

#[async_trait]
impl DecisionUsageSink for UsageLedgerDecisionSink {
    async fn record(&self, record: DecisionUsageRecord) -> Result<(), String> {
        let model_spec = format!("{}:{}", record.provider, record.model);
        let metric = build_usage_metric(
            "decisions",
            record.project_id.as_deref(),
            record.chat_id.as_deref(),
            record.run_id.as_deref(),
            &record.model_key,
            &model_spec,
            &record.usage,
            record.estimated_cost_usd,
        );
        record_usage(&self.usage_dir, metric, &self.failed_usage_writes);
        Ok(())
    }
}

/// Wraps the `decide` tool so an omitted `model` argument defaults to `selected_key`.
pub(crate) struct DefaultModelDecisionTool {
    pub inner: Arc<dyn ToolExecutor>,
    pub selected_key: Option<String>,
}

#[async_trait]
impl ToolExecutor for DefaultModelDecisionTool {
    fn spec(&self) -> ToolSpec {
        self.inner.spec()
    }

    async fn execute(&self, mut args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        if let Some(default_key) = &self.selected_key {
            if let Some(obj) = args.as_object_mut() {
                let missing_model = obj
                    .get("model")
                    .and_then(Value::as_str)
                    .is_none_or(|val| val.trim().is_empty());

                if missing_model {
                    obj.insert("model".to_owned(), Value::String(default_key.clone()));
                }
            }
        }

        self.inner.execute(args, ctx).await
    }
}
