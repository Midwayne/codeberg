//! Integration tests for `AgentLoop`, prompts, compaction, tasks, and proactive helpers.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::agent::{
    open_live_stream, AgentLoop, AgentLoopConfig, AgentLoopError, ChannelEventSink, EvidenceHit,
    EvidenceLedger, ModelLiveness, StepUsage, ToolObservation, TurnOptions,
};
use codeberg_agent::budget::{CacheStrategy, ModelProfile};
use codeberg_agent::context::{is_spill_preview, ContextStore};
use codeberg_agent::proactive::{
    evaluate_proactive_sleep, proactive_config, ProactiveConfig, ProactiveSleepDecision,
    ProactiveTracker, StepUsageTrackingProvider, MAX_NUDGES,
};
use codeberg_agent::prompts::{
    agent_system_sections, cached_instructions, offers_database, stable_cache_key,
    with_conversation_cache, with_tier_reminder, AgentSystemPromptOptions, McpPromptServer,
    McpPromptTool, RecallOptions, TIER_REMINDER,
};
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::tasks::{
    execute_task, theme_from_reply, title_from_reply, AuxiliaryTask, ChannelTaskEmitter,
    GenerateTask, TaskOutput, ThemeRequest, ThemeTask, TitleMessage, TitleTask,
};
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_llm::{
    CacheControl, ContentBlock, DemoProvider, FinishReason, LlmError, LlmProvider, Message,
    ModelEvent, ModelEventStream, ModelRequest, ModelResponse, ModelTarget, ModelTier, TokenUsage,
};
use codeberg_mcp::McpServerStatus;
use futures::stream;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::{mpsc, Barrier, Mutex};
use tokio_util::sync::CancellationToken;

struct GrepStubTool;

#[async_trait]
impl ToolExecutor for GrepStubTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "grep".to_owned(),
            description: "Search project text".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": { "pattern": { "type": "string" } }
            }),
            read_only: true,
            title: Some("Grep".to_owned()),
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let pattern = args.get("pattern").and_then(Value::as_str).unwrap_or("");
        ToolOutcome::ok(json!({ "matches": [format!("src/lib.rs:1:{pattern}")] }))
    }
}

struct BarrierTool {
    name: String,
    barrier: Arc<Barrier>,
    delay_ms: u64,
}

#[async_trait]
impl ToolExecutor for BarrierTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.clone(),
            description: "Synchronizes concurrent calls".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        self.barrier.wait().await;

        if self.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
        }

        let label = args.get("label").and_then(Value::as_str).unwrap_or("ok");
        ToolOutcome::ok(json!({ "label": label }))
    }
}

struct FailingTool;

#[async_trait]
impl ToolExecutor for FailingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "fail_tool".to_owned(),
            description: "Always fails".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        ToolOutcome::error("boom", "synthetic failure")
    }
}

struct HangingTool;

#[async_trait]
impl ToolExecutor for HangingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "hang_tool".to_owned(),
            description: "Blocks until cancelled".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        ctx.cancel.cancelled().await;
        ToolOutcome::error("cancelled", "cancelled")
    }
}

struct LargeOutputTool {
    payload: String,
}

#[async_trait]
impl ToolExecutor for LargeOutputTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "big_tool".to_owned(),
            description: "Emits a large string".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        ToolOutcome::ok(Value::String(self.payload.clone()))
    }
}

struct ScriptedProvider {
    steps: Arc<Mutex<Vec<Vec<ModelEvent>>>>,
    calls: Arc<AtomicUsize>,
    summary_calls: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl ScriptedProvider {
    fn new(steps: Vec<Vec<ModelEvent>>) -> Self {
        Self {
            steps: Arc::new(Mutex::new(steps)),
            calls: Arc::new(AtomicUsize::new(0)),
            summary_calls: Arc::new(AtomicUsize::new(0)),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().await.push(req);
        let events = self
            .steps
            .lock()
            .await
            .get(index)
            .cloned()
            .unwrap_or_default();

        Ok(Box::pin(stream::iter(events.into_iter().map(Ok))))
    }

    async fn generate(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        self.summary_calls.fetch_add(1, Ordering::SeqCst);

        Ok(ModelResponse {
            content: vec![ContentBlock::Text {
                text: "Objective: summarize old context.\nFindings: retained.".to_owned(),
            }],
            finish_reason: FinishReason::Stop,
            usage: Some(TokenUsage {
                input_tokens: 10,
                output_tokens: 8,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                reasoning_tokens: 0,
            }),
        })
    }
}

struct FlakySilentProvider {
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl LlmProvider for FlakySilentProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst);

        if attempt == 0 {
            return Ok(Box::pin(stream::unfold(cancel, |cancel| async move {
                cancel.cancelled().await;
                None
            })));
        }

        let events = vec![
            Ok(ModelEvent::TextStart {
                id: "t1".to_owned(),
            }),
            Ok(ModelEvent::TextDelta {
                id: "t1".to_owned(),
                delta: "recovered".to_owned(),
            }),
            Ok(ModelEvent::TextEnd {
                id: "t1".to_owned(),
            }),
            Ok(ModelEvent::Finish {
                reason: FinishReason::Stop,
            }),
        ];

        Ok(Box::pin(stream::iter(events)))
    }
}

struct MidStreamStallProvider;

#[async_trait]
impl LlmProvider for MidStreamStallProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let st = (0usize, cancel);

        Ok(Box::pin(stream::unfold(st, |(step, cancel)| async move {
            match step {
                0 => Some((
                    Ok(ModelEvent::TextStart {
                        id: "t1".to_owned(),
                    }),
                    (1, cancel),
                )),
                1 => Some((
                    Ok(ModelEvent::TextDelta {
                        id: "t1".to_owned(),
                        delta: "partial".to_owned(),
                    }),
                    (2, cancel),
                )),
                _ => {
                    cancel.cancelled().await;
                    None
                }
            }
        })))
    }
}

struct CancelMidStreamProvider {
    cancel: CancellationToken,
}

#[async_trait]
impl LlmProvider for CancelMidStreamProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let trigger = self.cancel.clone();

        Ok(Box::pin(stream::unfold(
            (0usize, trigger, cancel),
            |(step, trigger, cancel)| async move {
                match step {
                    0 => Some((
                        Ok(ModelEvent::TextStart {
                            id: "t1".to_owned(),
                        }),
                        (1, trigger, cancel),
                    )),
                    1 => Some((
                        Ok(ModelEvent::TextDelta {
                            id: "t1".to_owned(),
                            delta: "hello ".to_owned(),
                        }),
                        (2, trigger, cancel),
                    )),
                    2 => {
                        trigger.cancel();
                        cancel.cancelled().await;
                        None
                    }
                    _ => None,
                }
            },
        )))
    }
}

struct StaticReplyProvider {
    reply: String,
}

#[async_trait]
impl LlmProvider for StaticReplyProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        Ok(Box::pin(stream::empty()))
    }

    async fn generate(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        Ok(ModelResponse {
            content: vec![ContentBlock::Text {
                text: self.reply.clone(),
            }],
            finish_reason: FinishReason::Stop,
            usage: Some(TokenUsage {
                input_tokens: 12,
                output_tokens: 20,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                reasoning_tokens: 0,
            }),
        })
    }
}

fn demo_target() -> ModelTarget {
    ModelTarget::new("demo", "agent")
}

fn demo_config() -> AgentLoopConfig {
    let profile = ModelProfile {
        provider: "demo".to_owned(),
        model_id: "agent".to_owned(),
        context_window: 100_000,
        working_window: Some(100_000),
        cache: CacheStrategy::None,
    };

    AgentLoopConfig::new(demo_target(), "demo:agent", profile)
}

fn drain_chunks(rx: &mut mpsc::Receiver<UiStreamChunk>) -> Vec<UiStreamChunk> {
    let mut out = Vec::new();

    while let Ok(chunk) = rx.try_recv() {
        out.push(chunk);
    }

    out
}

#[tokio::test]
async fn demo_plain_turn_matches_golden_stream_lifecycle() {
    let provider: Arc<dyn LlmProvider> = Arc::new(DemoProvider::new(0));
    let agent = AgentLoop::new(provider, ToolRegistry::new(), demo_config());
    let (tx, mut rx) = mpsc::channel(256);
    let sink = ChannelEventSink::new(tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("Explain plain output")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .expect("demo plain turn should succeed");

    let chunks = drain_chunks(&mut rx);
    let types: Vec<String> = chunks.iter().map(UiStreamChunk::wire_type).collect();

    assert!(!result.cancelled);
    assert_eq!(result.steps, 1);
    assert_eq!(result.finish_reason, FinishReason::Stop);
    assert_eq!(types.first().map(String::as_str), Some("start"));
    assert_eq!(types.last().map(String::as_str), Some("finish"));
    assert!(types.contains(&"start-step".to_owned()));
    assert!(types.contains(&"reasoning-start".to_owned()));
    assert!(types.contains(&"reasoning-delta".to_owned()));
    assert!(types.contains(&"reasoning-end".to_owned()));
    assert!(types.contains(&"text-start".to_owned()));
    assert!(types.contains(&"text-delta".to_owned()));
    assert!(types.contains(&"text-end".to_owned()));
    assert!(types.contains(&"finish-step".to_owned()));
    assert!(!types.contains(&"tool-input-available".to_owned()));
}

#[tokio::test]
async fn demo_tool_call_turn_runs_grep_and_emits_usage_and_observations() {
    let provider: Arc<dyn LlmProvider> = Arc::new(DemoProvider::new(0));
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(GrepStubTool));

    let agent = AgentLoop::new(provider, registry, demo_config());
    let (chunk_tx, mut chunk_rx) = mpsc::channel(256);
    let (usage_tx, mut usage_rx) = mpsc::channel(16);
    let (obs_tx, mut obs_rx) = mpsc::channel(16);
    let sink = ChannelEventSink::new(chunk_tx)
        .with_usages(usage_tx)
        .with_observations(obs_tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("Where is chunking implemented?")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .expect("demo tool-call turn should succeed");

    let chunks = drain_chunks(&mut chunk_rx);
    let types: Vec<String> = chunks.iter().map(UiStreamChunk::wire_type).collect();
    let mut usages = Vec::<StepUsage>::new();

    while let Ok(u) = usage_rx.try_recv() {
        usages.push(u);
    }

    let mut observations = Vec::<ToolObservation>::new();

    while let Ok(obs) = obs_rx.try_recv() {
        observations.push(obs);
    }

    assert_eq!(result.steps, 2);
    assert_eq!(types.first().map(String::as_str), Some("start"));
    assert_eq!(types.last().map(String::as_str), Some("finish"));
    assert!(types.contains(&"tool-input-available".to_owned()));
    assert!(types.contains(&"tool-output-available".to_owned()));
    assert_eq!(usages.len(), 2);
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].tool_name, "grep");
    assert!(observations[0].error_code.is_none());
}

#[tokio::test]
async fn parallel_tools_execute_concurrently_and_preserve_order() {
    let barrier = Arc::new(Barrier::new(2));
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(BarrierTool {
        name: "bar_a".to_owned(),
        barrier: Arc::clone(&barrier),
        delay_ms: 40,
    }));
    registry.register(Arc::new(BarrierTool {
        name: "bar_b".to_owned(),
        barrier,
        delay_ms: 0,
    }));

    let provider: Arc<dyn LlmProvider> = Arc::new(ScriptedProvider::new(vec![
        vec![
            ModelEvent::ToolCallEnd {
                id: "c1".to_owned(),
                name: "bar_a".to_owned(),
                arguments: json!({ "label": "first" }),
                thought_signatures: Vec::new(),
            },
            ModelEvent::ToolCallEnd {
                id: "c2".to_owned(),
                name: "bar_b".to_owned(),
                arguments: json!({ "label": "second" }),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ],
        vec![
            ModelEvent::TextStart { id: "t".to_owned() },
            ModelEvent::TextDelta {
                id: "t".to_owned(),
                delta: "done".to_owned(),
            },
            ModelEvent::TextEnd { id: "t".to_owned() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ],
    ]));

    let agent = AgentLoop::new(provider, registry, demo_config());
    let (tx, mut rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let result = tokio::time::timeout(
        Duration::from_secs(2),
        agent.run_turn(
            vec![Message::user_text("run both")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        ),
    )
    .await
    .expect("parallel barrier must not deadlock")
    .expect("turn should succeed");

    let chunks = drain_chunks(&mut rx);
    let outputs: Vec<String> = chunks
        .into_iter()
        .filter_map(|chunk| match chunk {
            UiStreamChunk::ToolOutputAvailable { tool_call_id, .. } => Some(tool_call_id),
            _ => None,
        })
        .collect();

    assert_eq!(outputs, vec!["c1", "c2"]);
    assert_eq!(result.tool_observations[0].tool_call_id, "c1");
    assert_eq!(result.tool_observations[1].tool_call_id, "c2");
}

#[tokio::test]
async fn tool_error_unknown_tool_and_timeout_recover_cleanly() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(FailingTool));
    registry.register(Arc::new(HangingTool));

    let provider: Arc<dyn LlmProvider> = Arc::new(ScriptedProvider::new(vec![
        vec![
            ModelEvent::ToolCallEnd {
                id: "e1".to_owned(),
                name: "fail_tool".to_owned(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::ToolCallEnd {
                id: "e2".to_owned(),
                name: "missing_tool".to_owned(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::ToolCallEnd {
                id: "e3".to_owned(),
                name: "hang_tool".to_owned(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ],
        vec![
            ModelEvent::TextStart { id: "t".to_owned() },
            ModelEvent::TextDelta {
                id: "t".to_owned(),
                delta: "recovered".to_owned(),
            },
            ModelEvent::TextEnd { id: "t".to_owned() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ],
    ]));

    let mut cfg = demo_config();
    cfg.tool_timeout = Some(Duration::from_millis(40));

    let agent = AgentLoop::new(provider, registry, cfg);
    let (tx, mut rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("exercise errors")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .expect("loop should recover from tool errors and timeouts");

    let chunks = drain_chunks(&mut rx);
    let error_ids: Vec<String> = chunks
        .into_iter()
        .filter_map(|chunk| match chunk {
            UiStreamChunk::ToolOutputError { tool_call_id, .. } => Some(tool_call_id),
            _ => None,
        })
        .collect();

    assert_eq!(result.text, "recovered");
    assert_eq!(error_ids, vec!["e1", "e2", "e3"]);
    assert_eq!(
        result.tool_observations[0].error_code.as_deref(),
        Some("boom")
    );
    assert_eq!(
        result.tool_observations[1].error_code.as_deref(),
        Some("unknown_tool")
    );
    assert_eq!(
        result.tool_observations[2].error_code.as_deref(),
        Some("tool_timeout")
    );
}

#[tokio::test]
async fn large_tool_output_spills_and_budget_compacts_history() {
    let dir = TempDir::new().expect("tempdir");
    let store = Arc::new(ContextStore::open(dir.path()).expect("open context store"));
    let big_payload = "x".repeat(3_500);

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(LargeOutputTool {
        payload: big_payload,
    }));

    let scripted = Arc::new(ScriptedProvider::new(vec![
        vec![
            ModelEvent::ToolCallEnd {
                id: "s1".to_owned(),
                name: "big_tool".to_owned(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ],
        vec![
            ModelEvent::TextStart { id: "t".to_owned() },
            ModelEvent::TextDelta {
                id: "t".to_owned(),
                delta: "ok".to_owned(),
            },
            ModelEvent::TextEnd { id: "t".to_owned() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ],
    ]));
    let provider: Arc<dyn LlmProvider> = scripted.clone();

    let mut cfg = demo_config();
    cfg.context_store = Some(store);
    cfg.tool_output_limit = Some(100);
    cfg.profile = ModelProfile {
        provider: "demo".to_owned(),
        model_id: "tiny".to_owned(),
        context_window: 2_000,
        working_window: Some(2_000),
        cache: CacheStrategy::None,
    };
    cfg.summary_provider = Some(Arc::clone(&provider));
    cfg.summary_profile = Some(ModelProfile {
        provider: "demo".to_owned(),
        model_id: "summary".to_owned(),
        context_window: 16_000,
        working_window: Some(16_000),
        cache: CacheStrategy::None,
    });

    let agent = AgentLoop::new(provider, registry, cfg);
    let (tx, _rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let long_old = "old history detail ".repeat(400);
    let result = agent
        .run_turn(
            vec![
                Message::user_text(long_old),
                Message::assistant(vec![ContentBlock::Text {
                    text: "previous reply".to_owned(),
                }]),
                Message::user_text("current question"),
            ],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .expect("compaction and spilling should succeed");

    assert!(result.tool_observations[0].spilled);
    let spilled_val = result.tool_observations[0]
        .output
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(is_spill_preview(spilled_val));

    assert!(scripted.summary_calls.load(Ordering::SeqCst) >= 1);
    let sent_requests = scripted.requests.lock().await;
    let first_prompt_text = format!("{:?}", sent_requests[0].messages);
    assert!(first_prompt_text.contains("<conversation_summary>"));
}

#[tokio::test]
async fn liveness_retries_pre_output_timeout_and_aborts_mid_stream_stall() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let flaky = FlakySilentProvider {
        attempts: Arc::clone(&attempts),
    };
    let req = ModelRequest {
        target: demo_target(),
        system: Vec::new(),
        messages: vec![Message::user_text("hi")],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let liveness = ModelLiveness {
        request_ms: 40,
        idle_ms: 40,
        retries: 2,
        retry_base_ms: 5,
    };
    let cancel = CancellationToken::new();
    let mut stream = open_live_stream(&flaky, &req, liveness, &cancel)
        .await
        .expect("second attempt should succeed");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(matches!(
        stream.next_event(&cancel).await.unwrap(),
        Some(ModelEvent::TextStart { .. })
    ));

    let stalling = MidStreamStallProvider;
    let mut stalled_stream = open_live_stream(&stalling, &req, liveness, &cancel)
        .await
        .expect("initial events arrive before stall");
    assert!(stalled_stream.next_event(&cancel).await.unwrap().is_some());
    assert!(stalled_stream.next_event(&cancel).await.unwrap().is_some());

    let err = stalled_stream
        .next_event(&cancel)
        .await
        .expect_err("silence past idle_ms must stall");
    assert!(matches!(err, AgentLoopError::Stalled { idle_ms: 40 }));
    assert_eq!(err.code(), "model_stream_stalled");
}

#[tokio::test]
async fn mid_stream_cancellation_preserves_partial_text_and_closes_blocks() {
    let cancel = CancellationToken::new();
    let provider: Arc<dyn LlmProvider> = Arc::new(CancelMidStreamProvider {
        cancel: cancel.clone(),
    });
    let agent = AgentLoop::new(provider, ToolRegistry::new(), demo_config());
    let (tx, mut rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("stream then abort")],
            TurnOptions::default(),
            &sink,
            None,
            cancel,
        )
        .await
        .expect("cancelled turn returns partial result");

    let chunks = drain_chunks(&mut rx);
    let types: Vec<String> = chunks.iter().map(UiStreamChunk::wire_type).collect();

    assert!(result.cancelled);
    assert_eq!(result.text, "hello ");
    assert!(types.contains(&"text-start".to_owned()));
    assert!(types.contains(&"text-delta".to_owned()));
    assert!(types.contains(&"text-end".to_owned()));
    assert!(types.contains(&"finish-step".to_owned()));
    assert_eq!(types.last().map(String::as_str), Some("abort"));
    assert_eq!(result.messages.last().unwrap().content.len(), 1);
}

#[tokio::test]
async fn auxiliary_tasks_title_theme_and_generate_emit_task_results() {
    let demo = DemoProvider::new(0);
    let (tx, mut rx) = mpsc::channel(16);
    let emitter = ChannelTaskEmitter::new(tx);

    let title_task = AuxiliaryTask::Title(TitleTask {
        target: demo_target(),
        model_spec: "demo:agent".to_owned(),
        pricing: None,
        messages: vec![TitleMessage {
            role: "user".to_owned(),
            text: "How does indexing work".to_owned(),
            scheduled_follow_up: false,
        }],
    });

    let title_out = execute_task(&title_task, &demo, &emitter, CancellationToken::new())
        .await
        .expect("title task should succeed");
    assert_eq!(
        title_out,
        TaskOutput::Title(Some("How does indexing work".to_owned()))
    );

    let title_chunks = drain_chunks(&mut rx);
    assert_eq!(title_chunks.len(), 2);
    assert_eq!(title_chunks[0].wire_type(), "data-task-result");
    assert_eq!(title_chunks[1].wire_type(), "finish");

    let theme_provider = StaticReplyProvider {
        reply: "Here you go:\n```json\n{\"label\":\"Ocean\",\"palette\":{\"background\":\"#001122\"}}\n```".to_owned(),
    };
    let theme_task = AuxiliaryTask::Theme(ThemeTask {
        target: demo_target(),
        model_spec: "demo:agent".to_owned(),
        pricing: None,
        request: ThemeRequest {
            prompt: "deep ocean dark".to_owned(),
            animated: true,
            base: None,
        },
    });

    let theme_out = execute_task(
        &theme_task,
        &theme_provider,
        &emitter,
        CancellationToken::new(),
    )
    .await
    .expect("theme task should succeed");
    assert!(matches!(theme_out, TaskOutput::Theme(_)));
    let theme_chunks = drain_chunks(&mut rx);
    assert_eq!(theme_chunks[0].wire_type(), "data-task-result");
    assert_eq!(theme_chunks[1].wire_type(), "finish");

    let gen_provider = StaticReplyProvider {
        reply: "generated summary".to_owned(),
    };
    let gen_task = AuxiliaryTask::Generate(GenerateTask {
        target: demo_target(),
        model_spec: "demo:agent".to_owned(),
        pricing: None,
        system: Some("sys".to_owned()),
        prompt: "prompt".to_owned(),
        reasoning_effort: None,
        max_output_tokens: Some(128),
    });

    let gen_out = execute_task(&gen_task, &gen_provider, &emitter, CancellationToken::new())
        .await
        .expect("generate task should succeed");
    assert_eq!(
        gen_out,
        TaskOutput::Generate("generated summary".to_owned())
    );
    assert_eq!(
        title_from_reply("<think>hmm</think><title>Auth Flow?</title>").as_deref(),
        Some("Auth Flow")
    );
    assert!(theme_from_reply("no palette json here").is_err());
}

#[tokio::test]
async fn prompts_cache_breakpoints_ledger_and_proactive_sleep_behave_as_expected() {
    let db_server = McpPromptServer {
        name: "analytics".to_owned(),
        status: McpServerStatus::Connected { tool_count: 1 },
        tools: vec![McpPromptTool {
            name: "run_sql".to_owned(),
            callable: "mcp_analytics_run_sql".to_owned(),
        }],
        catalog_dir: None,
    };
    assert!(offers_database(std::slice::from_ref(&db_server)));

    let with_db = agent_system_sections(&AgentSystemPromptOptions {
        learning: RecallOptions::NONE,
        web_enabled: true,
        web_search_enabled: true,
        mcp: &[db_server],
        decisions: true,
        batch_max_calls: Some(8),
        context_root: Some("/ctx"),
        interactive_answers: true,
        ..AgentSystemPromptOptions::default()
    });
    assert!(with_db.dynamic.contains("Database queries:"));
    assert!(with_db.stable.contains("web_search"));
    assert!(with_db.stable.contains("Interactive web answers:"));

    let anthropic = ModelProfile {
        provider: "anthropic".to_owned(),
        model_id: "claude-sonnet-4".to_owned(),
        context_window: 1_000_000,
        working_window: Some(200_000),
        cache: CacheStrategy::Anthropic,
    };
    let sys_blocks = cached_instructions("stable", &anthropic, "dynamic");
    assert_eq!(sys_blocks.len(), 2);
    assert_eq!(sys_blocks[0].cache_control, Some(CacheControl::Ephemeral1h));
    assert_eq!(sys_blocks[1].cache_control, None);

    let msgs = vec![
        Message::user_text("q1"),
        Message::assistant(vec![ContentBlock::Text {
            text: "a1".to_owned(),
        }]),
        Message::user_text("q2"),
    ];
    let cached = with_conversation_cache(&msgs, &anthropic);
    assert_eq!(cached[0].cache_control, Some(CacheControl::Ephemeral));
    assert_eq!(cached[1].cache_control, None);
    assert_eq!(cached[2].cache_control, Some(CacheControl::Ephemeral));

    let reminded = with_tier_reminder(&[Message::user_text("hi")], Some(ModelTier::Light));
    let reminded_twice = with_tier_reminder(&reminded, Some(ModelTier::Light));
    assert_eq!(reminded, reminded_twice);
    assert!(reminded[0]
        .content
        .iter()
        .any(|b| matches!(b, ContentBlock::Text { text } if text == TIER_REMINDER)));
    assert_eq!(
        stable_cache_key("sys", &["a", "b"]),
        stable_cache_key("sys", &["a", "b"])
    );

    let mut ledger = EvidenceLedger::new(2);
    ledger.add(&[EvidenceHit {
        repo: Some("app".to_owned()),
        id: 1,
        path: "src/a.rs".to_owned(),
        start_line: 1,
        end_line: 5,
        symbol: Some("alpha".to_owned()),
    }]);
    assert!(ledger
        .render()
        .unwrap()
        .contains("[app] src/a.rs:1-5 alpha"));

    let cfg = proactive_config(|key| match key {
        "CODEBERG_PROACTIVE_USE" => Some("true".to_owned()),
        "CODEBERG_PROACTIVE_TOKENS" => Some("512".to_owned()),
        _ => None,
    });
    assert_eq!(
        cfg,
        Some(ProactiveConfig {
            max_output_tokens: 512
        })
    );

    let tracker = ProactiveTracker::new();
    let wrapped = StepUsageTrackingProvider::new(Arc::new(DemoProvider::new(0)), tracker.clone());
    let _ = wrapped
        .generate(
            ModelRequest {
                target: demo_target(),
                system: Vec::new(),
                messages: vec![Message::user_text("plain")],
                tools: Vec::new(),
                reasoning_effort: None,
                max_tokens: None,
                temperature: None,
                response_format: None,
                cache_control: None,
                prompt_cache_key: None,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(tracker.turn_output_tokens() > 0);

    let jobs = vec!["j1".to_owned()];
    for _ in 0..MAX_NUDGES {
        assert!(matches!(
            evaluate_proactive_sleep(cfg, &tracker, &jobs, Some(&jobs)),
            ProactiveSleepDecision::KeepWorking { .. }
        ));
    }
    assert_eq!(
        evaluate_proactive_sleep(cfg, &tracker, &jobs, Some(&jobs)),
        ProactiveSleepDecision::Sleep
    );
    assert!(matches!(
        evaluate_proactive_sleep(cfg, &tracker, &jobs, Some(&[])),
        ProactiveSleepDecision::AllFinished { .. }
    ));
}

#[tokio::test]
async fn turn_budget_disables_tools_and_requests_final_answer_on_last_step() {
    let scripted = Arc::new(ScriptedProvider::new(vec![
        vec![
            ModelEvent::ToolCallEnd {
                id: "t1".to_owned(),
                name: "grep".to_owned(),
                arguments: json!({ "pattern": "alpha" }),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ],
        vec![
            ModelEvent::TextStart { id: "a".to_owned() },
            ModelEvent::TextDelta {
                id: "a".to_owned(),
                delta: "final summary".to_owned(),
            },
            ModelEvent::TextEnd { id: "a".to_owned() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ],
    ]));

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(GrepStubTool));

    let mut cfg = demo_config();
    cfg.max_steps = Some(2);

    let agent = AgentLoop::new(scripted.clone(), registry, cfg);
    let (tx, _rx) = mpsc::channel(32);
    let sink = ChannelEventSink::new(tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("search thoroughly")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .expect("budgeted turn should complete");

    assert_eq!(result.steps, 2);
    assert_eq!(result.text, "final summary");

    let reqs = scripted.requests.lock().await;
    assert_eq!(reqs.len(), 2);
    assert!(!reqs[0].tools.is_empty());
    assert!(reqs[1].tools.is_empty());
    assert!(format!("{:?}", reqs[1].messages).contains(codeberg_agent::agent::FINAL_ANSWER_REQUEST));
}
