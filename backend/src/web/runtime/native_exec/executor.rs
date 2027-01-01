//! Native in-process `RunExecutor` running `codeberg_agent::agent::AgentLoop`.

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use codeberg_agent::agent::{
    model_liveness_from_env, tool_timeout_from_env, AgentLoop, AgentLoopConfig, ChannelEventSink,
    StepUsage, ToolObservation, TurnOptions,
};
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_d::run_manager::{
    BoxFuture, ExecutionEvent, ExecutionRequest, ExecutionStream, RunError, RunExecutor,
};
use codeberg_d::session_store::SessionStore;
use codeberg_d::ProjectRegistry;
use codeberg_learning::knowledge::capture_repositories;
use codeberg_learning::learning::{LearningRuntime, RepositoryVersion as LearningRepoVersion};
use codeberg_llm::GenaiProvider;
use codeberg_mcp::McpPool;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::messages::{prepare_turn_messages, PromptContext};
use super::provider::resolve_model;
use super::tools::{build_turn_tools, keyed_project_roots, TurnToolInputs};
use super::usage::build_usage_metric;
use crate::web::runtime::config::StandaloneEnv;
use crate::web::runtime::execution_bridge::record_usage;

/// Executes chat turns directly in-process with zero Node spawning and zero loopback HTTP.
pub(crate) struct NativeRunExecutor {
    pub project_id: String,
    pub project_dir: PathBuf,
    pub sessions_dir: PathBuf,
    pub learning_dir: PathBuf,
    pub home: PathBuf,
    pub daemon_url: String,
    pub env: StandaloneEnv,
    pub registry: ProjectRegistry,
    pub store: SessionStore,
    pub learning: Arc<LearningRuntime>,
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
        let daemon_url = self.daemon_url.clone();
        let env_cfg = self.env.clone();
        let registry = self.registry.clone();
        let store = self.store.clone();
        let learning = Arc::clone(&self.learning);
        let mcp_pool = Arc::clone(&self.mcp_pool);
        let mcp_bridge = Arc::clone(&self.mcp_bridge);
        let shared_genai = Arc::clone(&self.shared_genai);
        let failed_usage = Arc::clone(&self.failed_usage_writes);

        Box::pin(async move {
            let resolved =
                resolve_model(&home, &env_cfg, &shared_genai, request.selection.as_ref())
                    .map_err(|msg| RunError::service_unavailable("model_unavailable", msg))?;

            let keyed_roots = keyed_project_roots(&registry, &project_id);
            let project_roots: Vec<PathBuf> = keyed_roots.iter().map(|(_, p)| p.clone()).collect();
            let turn_tools = build_turn_tools(TurnToolInputs {
                home: &home,
                user_home: &env_cfg.user_home,
                project_id: &project_id,
                project_dir: &project_dir,
                sessions_dir: &sessions_dir,
                chat_id: &request.chat_id,
                daemon_url: &daemon_url,
                registry: &registry,
                mcp_pool: &mcp_pool,
                mcp_bridge: &mcp_bridge,
                shared_genai: &shared_genai,
                resolved: &resolved,
                keyed_roots: &keyed_roots,
            })
            .await;

            let context_root = turn_tools
                .context_store
                .as_ref()
                .map(|cs| cs.root().to_string_lossy().into_owned());
            let prepared = prepare_turn_messages(
                &request.messages,
                &PromptContext {
                    learning_dir: &learning_dir,
                    project_roots: &project_roots,
                    context_root: context_root.as_deref(),
                    mcp_servers: &turn_tools.mcp_servers,
                    web_enabled: turn_tools.web_enabled,
                    web_search_enabled: turn_tools.web_search_enabled,
                    has_vectors: turn_tools.has_vectors,
                    has_decisions: turn_tools.has_decisions,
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
            loop_cfg.learning = prepared.recall;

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
            let proj_for_usage = project_id.clone();
            let chat_for_usage = request.chat_id.clone();
            let run_for_usage = request.run_id.clone();

            tokio::spawn(forward_events(
                chunk_rx,
                obs_rx,
                usage_rx,
                event_tx,
                usage_dir,
                proj_for_usage,
                chat_for_usage,
                run_for_usage,
                model_key,
                failed_usage,
            ));

            let agent_loop = AgentLoop::new(resolved.provider, turn_tools.registry, loop_cfg);
            let backend_guard = turn_tools.backend;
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

async fn record_learning_session(
    store: &SessionStore,
    learning: &LearningRuntime,
    chat_id: &str,
    project_roots: &[PathBuf],
) {
    let Ok(Some(record)) = store.load(chat_id).await else {
        return;
    };

    let repos = capture_repositories(project_roots)
        .await
        .into_iter()
        .map(|repo| LearningRepoVersion {
            path: repo.path,
            branch: repo.branch,
            commit: repo.commit,
        })
        .collect::<Vec<_>>();

    let messages: Vec<Value> = record.messages;
    let _ = learning.record_session(chat_id, &messages, &repos);
}
