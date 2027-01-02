//! Native theme generation and `CodebaseStudyRunner` backed by `codeberg-agent` and `codeberg-llm`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_agent::agent::{
    model_liveness_from_env, AgentLoop, AgentLoopConfig, ChannelEventSink, ToolObservation,
    TurnOptions,
};
use codeberg_agent::tasks::theme::{run_theme_task, ThemeRequest, ThemeTask};
use codeberg_agent::tasks::{TaskEmitter, TaskUsage};
use codeberg_agent::tools::codebase::{build_codebase_tools, CodebaseToolOptions};
use codeberg_agent::{CodeSearchBackend, ToolRegistry};
use codeberg_d::local_views::themes::ThemeGenerateRequest;
use codeberg_d::ProjectRegistry;
use codeberg_learning::knowledge::{CodebaseStudyResult, CodebaseStudyRunner};
use codeberg_learning::LearningError;
use codeberg_llm::GenaiProvider;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::provider::{resolve_model, resolve_role_model, ModelRole};
use super::usage::{build_usage_metric, record_usage};
use crate::web::runtime::config::StandaloneEnv;
use crate::web::runtime::hub::RuntimeHub;

const STUDY_SYSTEM: &str = "You are studying a project codebase before questions arrive. \
Summarize architecture, key files, main flows, conventions, and gotchas using only verified facts.";

const STUDY_START: &str =
    "Write concise codebase notes in Markdown under Overview, Map, Flows, Conventions, and Gotchas.";

const MAX_STUDY_STEPS: usize = 8;

/// Executes `/api/themes/generate` directly in-process via `codeberg_agent::tasks::theme`.
pub(crate) async fn run_native_theme(
    hub: &Arc<RuntimeHub>,
    validated: ThemeGenerateRequest,
    selection: Option<Value>,
) -> Result<Value, String> {
    let resolved = resolve_model(&hub.home, &hub.env, &hub.shared_genai, selection.as_ref())?;

    let task = ThemeTask {
        target: resolved.target,
        model_spec: resolved.model_spec,
        pricing: resolved.pricing,
        request: ThemeRequest {
            prompt: validated.prompt,
            animated: validated.animated,
            base: validated.base.map(Value::Object),
        },
    };

    let emitter = UsageTaskEmitter {
        usage_dir: hub.home.join("usage"),
        model_key: resolved.model_key,
        failed_usage_writes: Arc::clone(&hub.failed_usage_writes),
    };

    run_theme_task(
        &task,
        resolved.provider.as_ref(),
        &emitter,
        CancellationToken::new(),
    )
    .await
    .map_err(|err| err.to_string())
}

struct UsageTaskEmitter {
    usage_dir: PathBuf,
    model_key: String,
    failed_usage_writes: Arc<AtomicU64>,
}

#[async_trait]
impl TaskEmitter for UsageTaskEmitter {
    async fn emit(&self, _chunk: codeberg_agent::stream_v1::UiStreamChunk) {}

    async fn on_usage(&self, usage: TaskUsage) {
        let metric = build_usage_metric(
            "chat",
            None,
            None,
            None,
            &self.model_key,
            &usage.model_spec,
            &usage.usage,
            usage.cost_usd,
        );
        record_usage(&self.usage_dir, metric, &self.failed_usage_writes);
    }
}

/// Runs read-only in-process codebase studies for `KnowledgeEngine`.
pub(crate) struct NativeCodebaseStudyRunner {
    project_id: String,
    home: PathBuf,
    env: StandaloneEnv,
    registry: ProjectRegistry,
    shared_genai: Arc<GenaiProvider>,
    failed_usage_writes: Arc<AtomicU64>,
}

impl NativeCodebaseStudyRunner {
    pub(crate) fn new(
        project_id: String,
        home: PathBuf,
        env: StandaloneEnv,
        registry: ProjectRegistry,
        shared_genai: Arc<GenaiProvider>,
        failed_usage_writes: Arc<AtomicU64>,
    ) -> Self {
        Self {
            project_id,
            home,
            env,
            registry,
            shared_genai,
            failed_usage_writes,
        }
    }
}

#[async_trait]
impl CodebaseStudyRunner for NativeCodebaseStudyRunner {
    async fn study(
        &self,
        budget_tokens: u32,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError> {
        let resolved = resolve_role_model(
            &self.home,
            &self.env,
            &self.shared_genai,
            ModelRole::Learning,
        )
        .ok_or_else(|| {
            LearningError::InvalidInput(
                "No learning model is configured for codebase study.".into(),
            )
        })?;

        let backend = self
            .registry
            .code_search_backend(Some(&self.project_id))
            .await
            .ok();
        let mut tools = ToolRegistry::new();

        if let Some(ref in_proc) = backend {
            let search_backend: Arc<dyn CodeSearchBackend> = Arc::new(in_proc.clone());

            if let Ok(codebase_tools) =
                build_codebase_tools(search_backend, CodebaseToolOptions::default()).await
            {
                for tool in codebase_tools {
                    if tool.spec().read_only {
                        tools.register(tool);
                    }
                }
            }
        }

        let mut cfg = AgentLoopConfig::new(
            resolved.target.clone(),
            resolved.model_spec.clone(),
            resolved.profile.clone(),
        );
        cfg.pricing = resolved.pricing.clone();
        cfg.reasoning_effort = resolved.reasoning_effort;
        cfg.max_output_tokens = Some(budget_tokens);
        cfg.max_steps = Some(MAX_STUDY_STEPS);
        cfg.liveness = model_liveness_from_env(|key| std::env::var(key).ok());
        cfg.emit_start_and_finish = false;

        let agent_loop = AgentLoop::new(resolved.provider, tools, cfg);
        let (tx, mut rx) = mpsc::channel(64);
        let (obs_tx, mut obs_rx) = mpsc::channel(128);
        let sink = ChannelEventSink::new(tx).with_observations(obs_tx);
        let drain_chunks = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let collect_files = tokio::spawn(async move {
            let mut files = BTreeSet::new();

            while let Some(obs) = obs_rx.recv().await {
                collect_observation_files(&obs, &mut files);
            }

            files.into_iter().collect::<Vec<String>>()
        });

        let outcome = agent_loop
            .run_turn(
                vec![codeberg_llm::Message::user_text(STUDY_START)],
                TurnOptions {
                    project_id: Some(self.project_id.clone()),
                    stable_system: STUDY_SYSTEM.to_owned(),
                    ..TurnOptions::default()
                },
                &sink,
                None,
                cancel,
            )
            .await;

        drop(sink);
        drop(backend);
        let _ = drain_chunks.await;
        let files = collect_files.await.unwrap_or_default();

        let result = outcome.map_err(|err| LearningError::Storage(err.to_string()))?;

        if result.cancelled {
            return Err(LearningError::Cancelled);
        }

        let usage_dir = self.home.join("usage");
        let mut output_tokens = 0u64;

        for step in &result.step_usages {
            output_tokens = output_tokens.saturating_add(step.usage.output_tokens);
            let metric = build_usage_metric(
                "learning",
                Some(&self.project_id),
                None,
                None,
                &resolved.model_key,
                &step.model_spec,
                &step.usage,
                step.cost_usd,
            );
            record_usage(&usage_dir, metric, &self.failed_usage_writes);
        }

        let notes = result.text.trim().to_owned();

        if notes.is_empty() {
            return Err(LearningError::InvalidInput(
                "The study finished without notes.".into(),
            ));
        }

        Ok(CodebaseStudyResult {
            notes,
            files,
            output_tokens,
            model: Some(resolved.model_spec),
        })
    }
}

fn collect_observation_files(obs: &ToolObservation, out: &mut BTreeSet<String>) {
    if let Some(path) = obs
        .input
        .get("path")
        .or_else(|| obs.input.get("file"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        out.insert(path.to_owned());
    }

    if let Some(output) = &obs.output {
        collect_paths_from_value(output, out);
    }
}

fn collect_paths_from_value(value: &Value, out: &mut BTreeSet<String>) {
    if let Some(path) = value
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        out.insert(path.to_owned());
    }

    for key in ["results", "matches", "files"] {
        if let Some(items) = value.get(key).and_then(Value::as_array) {
            for item in items {
                if let Some(path) = item.as_str().filter(|s| !s.trim().is_empty()) {
                    out.insert(path.to_owned());
                } else if let Some(path) = item
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    out.insert(path.to_owned());
                }
            }
        }
    }
}
