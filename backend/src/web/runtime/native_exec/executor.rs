//! Native in-process `RunExecutor` running `codeberg_agent::agent::AgentLoop`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock, Weak};

use codeberg_agent::agent::{
    model_liveness_from_env, tool_timeout_from_env, AgentLoop, AgentLoopConfig, ChannelEventSink,
    StepUsage, ToolObservation, TurnOptions,
};
use codeberg_agent::proactive::{proactive_config, ProactiveTracker};
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_d::platform::read_bounded_nofollow;
use codeberg_d::run_manager::{
    BoxFuture, ExecutionEvent, ExecutionRequest, ExecutionStream, RunError, RunExecutor,
};
use codeberg_d::schedules::ProjectScheduler;
use codeberg_d::session_store::SessionStore;
use codeberg_d::ProjectRegistry;
use codeberg_learning::knowledge::{capture_repositories, KnowledgeEngine};
use codeberg_learning::learning::{LearningRuntime, RepositoryVersion as LearningRepoVersion};
use codeberg_llm::{ContentBlock, GenaiProvider, Message, ModelTier};
use codeberg_mcp::McpPool;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::context_stats::context_report_hook;
use super::messages::{diagram_requested, prepare_turn_messages, PromptContext};
use super::provider::{resolve_choice_model, resolve_model, resolve_role_model, ModelRole};
use super::tools::{build_turn_tools, keyed_project_roots, TurnToolInputs};
use super::tools_subagents::merged_env;
use super::usage::{build_usage_metric, record_usage};
use crate::web::runtime::config::StandaloneEnv;
use crate::web::runtime::controls::{BrowserHub, StandaloneTools};

const MAX_INSTRUCTIONS_FILE_BYTES: u64 = 256 * 1024;

/// Executes chat turns directly in-process with zero Node spawning and zero loopback HTTP.
pub(crate) struct NativeRunExecutor {
    pub project_id: String,
    pub project_dir: PathBuf,
    pub sessions_dir: PathBuf,
    pub learning_dir: PathBuf,
    pub home: PathBuf,
    pub web_canvas_url: String,
    pub env: StandaloneEnv,
    pub tools: StandaloneTools,
    pub browsers: Arc<BrowserHub>,
    pub registry: ProjectRegistry,
    pub store: SessionStore,
    pub learning: Arc<LearningRuntime>,
    pub knowledge: Arc<KnowledgeEngine>,
    pub scheduler: Arc<OnceLock<Weak<ProjectScheduler>>>,
    pub mcp_pool: Arc<McpPool>,
    pub mcp_bridge: Arc<McpBridge>,
    pub shared_genai: Arc<GenaiProvider>,
    pub failed_usage_writes: Arc<AtomicU64>,
}

impl RunExecutor for NativeRunExecutor {
    fn start(&self, request: ExecutionRequest) -> BoxFuture<'_, Result<ExecutionStream, RunError>> {
        let project_id = self.project_id.clone();
        let project_dir = self.project_dir.clone();
        let sessions_dir = self.sessions_dir.clone();
        let learning_dir = self.learning_dir.clone();
        let home = self.home.clone();
        let web_canvas_url = self.web_canvas_url.clone();
        let env_cfg = self.env.clone();
        let tools_ctrl = self.tools.clone();
        let browsers = Arc::clone(&self.browsers);
        let registry = self.registry.clone();
        let store = self.store.clone();
        let learning = Arc::clone(&self.learning);
        let knowledge = Arc::clone(&self.knowledge);
        let scheduler = self.scheduler.get().and_then(Weak::upgrade);
        let mcp_pool = Arc::clone(&self.mcp_pool);
        let mcp_bridge = Arc::clone(&self.mcp_bridge);
        let shared_genai = Arc::clone(&self.shared_genai);
        let failed_usage = Arc::clone(&self.failed_usage_writes);

        Box::pin(async move {
            let resolved =
                resolve_model(&home, &env_cfg, &shared_genai, request.selection.as_ref())
                    .map_err(|msg| RunError::service_unavailable("model_unavailable", msg))?;

            let tools_env = tools_ctrl.environment().await;
            let diagrams = diagram_requested(&request.messages);
            let keyed_roots = keyed_project_roots(&registry, &project_id);
            let project_roots: Vec<PathBuf> = keyed_roots.iter().map(|(_, p)| p.clone()).collect();

            let turn_tools = build_turn_tools(TurnToolInputs {
                home: &home,
                env_cfg: &env_cfg,
                project_id: &project_id,
                project_dir: &project_dir,
                sessions_dir: &sessions_dir,
                chat_id: &request.chat_id,
                run_id: &request.run_id,
                web_canvas_url: &web_canvas_url,
                diagrams,
                selection: request.selection.as_ref(),
                tools_env: &tools_env,
                registry: &registry,
                learning: &learning,
                knowledge: &knowledge,
                scheduler,
                browsers: &browsers,
                mcp_pool: &mcp_pool,
                mcp_bridge: &mcp_bridge,
                shared_genai: &shared_genai,
                failed_usage_writes: &failed_usage,
                resolved: &resolved,
                keyed_roots: &keyed_roots,
            })
            .await;

            let context_root = turn_tools
                .context_store
                .as_ref()
                .map(|cs| cs.root().to_string_lossy().into_owned());
            let tool_names: Vec<String> = turn_tools
                .registry
                .specs()
                .into_iter()
                .map(|spec| spec.name)
                .collect();
            let custom_instructions = resolved
                .overrides
                .as_ref()
                .and_then(|ov| ov.instructions_file.as_deref())
                .and_then(load_instructions_file);
            let light =
                resolved.overrides.as_ref().and_then(|ov| ov.tier) == Some(ModelTier::Light);

            let prepared = prepare_turn_messages(
                &request.messages,
                &PromptContext {
                    learning_dir: &learning_dir,
                    keyed_roots: &keyed_roots,
                    context_root: context_root.as_deref(),
                    mcp_servers: &turn_tools.mcp_servers,
                    skills: &turn_tools.skills,
                    tool_names: &tool_names,
                    web_enabled: turn_tools.web_enabled,
                    web_search_enabled: turn_tools.web_search_enabled,
                    has_vectors: turn_tools.has_vectors,
                    has_decisions: turn_tools.has_decisions,
                    has_batch: turn_tools.has_batch,
                    light,
                    diagrams,
                    custom_instructions: custom_instructions.as_deref(),
                },
            )
            .await;

            let mut loop_cfg = AgentLoopConfig::new(
                resolved.target.clone(),
                resolved.model_spec.clone(),
                resolved.profile.clone(),
            );
            loop_cfg.pricing = resolved.pricing.clone();
            loop_cfg.reasoning_effort = resolved.reasoning_effort;
            loop_cfg.max_output_tokens = resolved.max_output_tokens;
            loop_cfg.context_store = turn_tools.context_store.clone();
            loop_cfg.tool_timeout = tool_timeout_from_env(|key| std::env::var(key).ok());
            loop_cfg.liveness = model_liveness_from_env(|key| std::env::var(key).ok());
            loop_cfg.max_steps = parse_max_turn_steps();
            loop_cfg.cache_key_seed = Some(format!("{project_id}:{}", request.chat_id));
            loop_cfg.learning = prepared.recall;
            loop_cfg.on_context_report = Some(context_report_hook(
                sessions_dir.clone(),
                request.chat_id.clone(),
            ));

            if let Some(overrides) = &resolved.overrides {
                loop_cfg.tier = overrides.tier;
                loop_cfg.tool_output_limit = overrides.tool_output_limit.map(|v| v as usize);
            }

            if let Some(summary) = request
                .selection
                .as_ref()
                .and_then(|sel| sel.get("summary"))
                .and_then(|choice| resolve_choice_model(&home, &env_cfg, &shared_genai, choice))
                .or_else(|| resolve_role_model(&home, &env_cfg, &shared_genai, ModelRole::Summary))
            {
                loop_cfg.summary_provider = Some(summary.provider);
                loop_cfg.summary_target = Some(summary.target);
                loop_cfg.summary_profile = Some(summary.profile);
            }

            if let Some(proactive) = proactive_config(|key| merged_env(&tools_env, key)) {
                loop_cfg.proactive = Some(proactive);
                loop_cfg.proactive_tracker = Some(ProactiveTracker::new());
            }

            if turn_tools.mcp_active {
                let bridge_filter = Arc::clone(&mcp_bridge);
                let proj_filter = project_id.clone();
                let scope_filter = request.run_id.clone();
                let referenced = collect_referenced_tools(&prepared.messages);

                loop_cfg.active_tools_filter = Some(Arc::new(move |specs| {
                    let all_names: Vec<String> = specs.iter().map(|s| s.name.clone()).collect();
                    match bridge_filter.select_active_tools_for_scope(
                        &proj_filter,
                        Some(&scope_filter),
                        &all_names,
                        &referenced,
                    ) {
                        Some(allowed) => {
                            let set: HashSet<&str> = allowed.iter().map(String::as_str).collect();
                            specs
                                .iter()
                                .filter(|s| set.contains(s.name.as_str()))
                                .cloned()
                                .collect()
                        }
                        None => specs.to_vec(),
                    }
                }));
            }

            let (event_tx, event_rx) = mpsc::channel(256);
            let (chunk_tx, chunk_rx) = mpsc::channel(256);
            let (usage_tx, usage_rx) = mpsc::channel(64);
            let (obs_tx, obs_rx) = mpsc::channel(128);
            let sink = ChannelEventSink::new(chunk_tx)
                .with_usages(usage_tx)
                .with_observations(obs_tx);
            let progress_tx = sink.chunk_sender();

            let cancel = CancellationToken::new();
            let cancel_for_sig = cancel.clone();
            let mut signal = request.signal;
            tokio::spawn(async move {
                let _ = signal.cancelled().await;
                cancel_for_sig.cancel();
            });

            let turn_opts = TurnOptions {
                message_id: Some(format!("msg-{}", request.run_id)),
                project_id: Some(project_id.clone()),
                chat_id: Some(request.chat_id.clone()),
                run_id: Some(request.run_id.clone()),
                stable_system: prepared.stable_system,
                dynamic_system: prepared.dynamic_system,
            };

            let model_key = resolved.model_key.clone();
            let usage_dir = home.join("usage");

            tokio::spawn(forward_events(
                chunk_rx,
                obs_rx,
                usage_rx,
                event_tx,
                usage_dir,
                project_id.clone(),
                request.chat_id.clone(),
                request.run_id.clone(),
                model_key,
                failed_usage,
            ));

            let agent_loop = AgentLoop::new(resolved.provider, turn_tools.registry, loop_cfg);
            let backend_guard = turn_tools.backend;
            let mcp_bridge_reset = Arc::clone(&mcp_bridge);
            let proj_reset = project_id.clone();
            let run_reset = request.run_id.clone();

            tokio::spawn(async move {
                let _keep_lease_until_turn_end = backend_guard;
                let _ = agent_loop
                    .run_turn(
                        prepared.messages,
                        turn_opts,
                        &sink,
                        Some(progress_tx),
                        cancel,
                    )
                    .await;
                mcp_bridge_reset.reset_scope(&proj_reset, &run_reset);
            });

            let chat_for_learn = request.chat_id;
            let mut stream = ExecutionStream::new(event_rx);
            stream.on_close = Some(Box::new(move || {
                Box::pin(async move {
                    record_learning_session(&store, &learning, &chat_for_learn, &project_roots)
                        .await;
                })
            }));

            Ok(stream)
        })
    }
}

fn load_instructions_file(path: &Path) -> Option<String> {
    let bytes = read_bounded_nofollow(path, MAX_INSTRUCTIONS_FILE_BYTES)
        .ok()
        .flatten()?;
    let text = String::from_utf8(bytes).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_max_turn_steps() -> Option<usize> {
    let raw = std::env::var("CODEBERG_MAX_TURN_STEPS").ok()?;
    let trimmed = raw.trim();

    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    trimmed.parse::<usize>().ok().filter(|&n| n > 0)
}

fn collect_referenced_tools(messages: &[Message]) -> Vec<String> {
    let mut names = Vec::new();

    for message in messages {
        for block in &message.content {
            if let ContentBlock::ToolCall { name, .. } = block {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
    }

    names
}

#[allow(clippy::too_many_arguments)]
async fn forward_events(
    mut chunk_rx: mpsc::Receiver<UiStreamChunk>,
    mut obs_rx: mpsc::Receiver<ToolObservation>,
    mut usage_rx: mpsc::Receiver<StepUsage>,
    event_tx: mpsc::Sender<ExecutionEvent>,
    usage_dir: PathBuf,
    project_id: String,
    chat_id: String,
    run_id: String,
    model_key: String,
    failed_usage: Arc<AtomicU64>,
) {
    let mut chunks_open = true;
    let mut obs_open = true;
    let mut usages_open = true;

    while chunks_open || obs_open || usages_open {
        tokio::select! {
            biased;
            chunk = chunk_rx.recv(), if chunks_open => match chunk {
                Some(item) => {
                    if let Ok(value) = serde_json::to_value(&item) {
                        if event_tx.send(ExecutionEvent::Chunk(value)).await.is_err() {
                            break;
                        }
                    }
                }
                None => chunks_open = false,
            },
            obs = obs_rx.recv(), if obs_open => match obs {
                Some(item) => {
                    if let Ok(value) = serde_json::to_value(&item) {
                        if event_tx.send(ExecutionEvent::Tool(value)).await.is_err() {
                            break;
                        }
                    }
                }
                None => obs_open = false,
            },
            usage = usage_rx.recv(), if usages_open => match usage {
                Some(step) => {
                    let metric = build_usage_metric(
                        "chat",
                        Some(&project_id),
                        Some(&chat_id),
                        Some(&run_id),
                        &model_key,
                        &step.model_spec,
                        &step.usage,
                        step.cost_usd,
                    );
                    record_usage(&usage_dir, metric, &failed_usage);
                }
                None => usages_open = false,
            },
        }
    }
}

pub(crate) async fn record_learning_session(
    store: &SessionStore,
    learning: &Arc<LearningRuntime>,
    chat_id: &str,
    project_roots: &[PathBuf],
) {
    if !learning.env_enabled() {
        return;
    }

    let capture_enabled = learning
        .settings()
        .ok()
        .is_some_and(|settings| settings.enabled && settings.history && settings.history_capture);

    if !capture_enabled {
        return;
    }

    let Ok(Some(record)) = store.load(chat_id).await else {
        return;
    };

    if record.messages.is_empty() {
        return;
    }

    let repos = capture_repositories(project_roots)
        .await
        .into_iter()
        .map(|repo| LearningRepoVersion {
            path: repo.path,
            branch: repo.branch,
            commit: repo.commit,
        })
        .collect::<Vec<_>>();

    let learning = Arc::clone(learning);
    let chat_id = chat_id.to_owned();
    let _ = tokio::task::spawn_blocking(move || {
        learning.record_session_with_parent(
            &chat_id,
            &record.messages,
            &repos,
            record.parent_id.as_deref(),
        )
    })
    .await;
}
