//! Regression tests for Wave B1 audit fixes across `AgentLoop`, compaction, streaming, prompts, tasks, and proactive sleep.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::FixedOffset;
use codeberg_agent::agent::{
    open_live_stream, prepare_compacted_request, summarize_within_window_with_timeout, AgentLoop,
    AgentLoopConfig, AgentLoopError, ChannelEventSink, CompactionContext, ModelLiveness,
    TurnOptions,
};
use codeberg_agent::budget::{CacheStrategy, ContextRequestReport, ModelProfile, RequestUsage};
use codeberg_agent::context::ContextStore;
use codeberg_agent::proactive::{
    evaluate_proactive_sleep, ProactiveConfig, ProactiveSleepDecision, ProactiveTracker, MAX_NUDGES,
};
use codeberg_agent::prompts::{clock_context, resolve_local_time_zone};
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::tasks::title_from_reply;
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_llm::{
    CacheControl, ContentBlock, FinishReason, LlmError, LlmProvider, Message, ModelEvent,
    ModelEventStream, ModelRequest, ModelResponse, ModelTarget, ReasoningEffort, Role, SystemBlock,
    TokenUsage,
};
use futures::stream;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

struct EchoTool {
    name: &'static str,
    response: Value,
}

#[async_trait]
impl ToolExecutor for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: format!("Stub tool {}", self.name),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        ToolOutcome::ok(self.response.clone())
    }
}

struct AuditProvider {
    steps: Mutex<Vec<Result<Vec<ModelEvent>, LlmError>>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
    stream_calls: Arc<AtomicUsize>,
    summary_calls: Arc<AtomicUsize>,
    summary_response: Mutex<SummaryBehavior>,
}

enum SummaryBehavior {
    Ok(String, FinishReason),
    Err(LlmError),
    Hang,
}

impl AuditProvider {
    fn new(steps: Vec<Result<Vec<ModelEvent>, LlmError>>) -> Self {
        Self {
            steps: Mutex::new(steps),
            requests: Arc::new(Mutex::new(Vec::new())),
            stream_calls: Arc::new(AtomicUsize::new(0)),
            summary_calls: Arc::new(AtomicUsize::new(0)),
            summary_response: Mutex::new(SummaryBehavior::Ok(
                "Summary of archived history.".to_owned(),
                FinishReason::Stop,
            )),
        }
    }

    fn with_summary_behavior(self, behavior: SummaryBehavior) -> Self {
        Self {
            summary_response: Mutex::new(behavior),
            ..self
        }
    }
}

#[async_trait]
impl LlmProvider for AuditProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let idx = self.stream_calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().await.push(req);

        let guard = self.steps.lock().await;
        match guard.get(idx) {
            Some(Ok(events)) => Ok(Box::pin(stream::iter(events.clone().into_iter().map(Ok)))),
            Some(Err(err)) => Err(clone_llm_error(err)),
            None => Ok(Box::pin(stream::iter(Vec::new()))),
        }
    }

    async fn generate(
        &self,
        _req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        self.summary_calls.fetch_add(1, Ordering::SeqCst);
        let guard = self.summary_response.lock().await;

        match &*guard {
            SummaryBehavior::Ok(text, reason) => Ok(ModelResponse {
                content: vec![ContentBlock::Text { text: text.clone() }],
                finish_reason: *reason,
                usage: Some(TokenUsage::default()),
            }),
            SummaryBehavior::Err(err) => Err(clone_llm_error(err)),
            SummaryBehavior::Hang => {
                drop(guard);
                cancel.cancelled().await;
                Err(LlmError::Cancelled)
            }
        }
    }
}

fn clone_llm_error(err: &LlmError) -> LlmError {
    match err {
        LlmError::Configuration(m) => LlmError::Configuration(m.clone()),
        LlmError::Auth(m) => LlmError::Auth(m.clone()),
        LlmError::RateLimited {
            message,
            retry_after_ms,
        } => LlmError::RateLimited {
            message: message.clone(),
            retry_after_ms: *retry_after_ms,
        },
        LlmError::Provider { code, message } => LlmError::Provider {
            code: *code,
            message: message.clone(),
        },
        LlmError::Cancelled => LlmError::Cancelled,
        LlmError::Timeout(m) => LlmError::Timeout(m.clone()),
        LlmError::InvalidResponse(m) => LlmError::InvalidResponse(m.clone()),
    }
}

fn anthropic_profile(working_window: usize) -> ModelProfile {
    ModelProfile {
        provider: "anthropic".to_owned(),
        model_id: "claude-sonnet-4".to_owned(),
        context_window: 200_000,
        working_window: Some(working_window),
        cache: CacheStrategy::Anthropic,
    }
}

fn openai_profile() -> ModelProfile {
    ModelProfile {
        provider: "openai".to_owned(),
        model_id: "gpt-5".to_owned(),
        context_window: 1_000_000,
        working_window: Some(200_000),
        cache: CacheStrategy::Openai,
    }
}

fn test_target(provider: &str, model: &str) -> ModelTarget {
    ModelTarget::new(provider, model)
}

#[tokio::test]
async fn non_compacted_and_compacted_steps_preserve_cache_control_signatures_and_redacted_blocks() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ContextStore::open(dir.path().join("ctx")).unwrap());
    let profile = anthropic_profile(200_000);

    let provider = Arc::new(AuditProvider::new(vec![
        Ok(vec![
            ModelEvent::ReasoningStart { id: "r1".into() },
            ModelEvent::ReasoningDelta {
                id: "r1".into(),
                delta: "thinking...".into(),
            },
            ModelEvent::ReasoningEnd {
                id: "r1".into(),
                signature: Some("sig-anthropic-1".into()),
            },
            ModelEvent::RedactedReasoning {
                data: "opaque-redacted-blob".into(),
                index: None,
            },
            ModelEvent::ToolCallEnd {
                id: "tc1".into(),
                name: "ping".into(),
                arguments: json!({}),
                thought_signatures: vec!["gem-thought-sig".into()],
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ]),
        Ok(vec![
            ModelEvent::TextStart { id: "t1".into() },
            ModelEvent::TextDelta {
                id: "t1".into(),
                delta: "done".into(),
            },
            ModelEvent::TextEnd { id: "t1".into() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool {
        name: "ping",
        response: json!({ "ok": true }),
    }));

    let mut cfg = AgentLoopConfig::new(
        test_target("anthropic", "claude-sonnet-4"),
        "anthropic:claude-sonnet-4",
        profile.clone(),
    );
    cfg.context_store = Some(Arc::clone(&store));

    let agent = AgentLoop::new(provider.clone(), tools, cfg);
    let (tx, _rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let result = agent
        .run_turn(
            vec![Message::user_text("check")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.steps, 2);

    // Non-compacted step 2 request must preserve cache_control, signatures, and RedactedReasoning.
    let sent = provider.requests.lock().await;
    assert_eq!(sent.len(), 2);
    let step2 = &sent[1];
    assert!(step2
        .messages
        .iter()
        .any(|m| m.cache_control == Some(CacheControl::Ephemeral)));
    let assistant = step2
        .messages
        .iter()
        .find(|m| m.role == Role::Assistant)
        .expect("assistant message present");
    assert!(assistant.content.contains(&ContentBlock::Reasoning {
        text: "thinking...".into(),
        signature: Some("sig-anthropic-1".into()),
    }));
    assert!(assistant
        .content
        .contains(&ContentBlock::RedactedReasoning {
            data: "opaque-redacted-blob".into(),
        }));
    assert!(assistant.content.contains(&ContentBlock::ToolCall {
        id: "tc1".into(),
        name: "ping".into(),
        arguments: json!({}),
        thought_signatures: vec!["gem-thought-sig".into()],
    }));

    // Compacted step must ALSO preserve signatures, RedactedReasoning, and reapply cache_control!
    let compact_profile = anthropic_profile(600);
    let compact_req = ModelRequest {
        target: test_target("anthropic", "claude-sonnet-4"),
        system: vec![SystemBlock::new("sys")],
        messages: vec![
            Message::user_text("old question ".repeat(80)),
            Message::assistant(vec![ContentBlock::Text {
                text: "old answer ".repeat(80),
            }]),
            Message::user_text("latest question"),
            Message::assistant(vec![
                ContentBlock::Reasoning {
                    text: "recent thought".into(),
                    signature: Some("sig-recent".into()),
                },
                ContentBlock::RedactedReasoning {
                    data: "redacted-recent".into(),
                },
                ContentBlock::ToolCall {
                    id: "tc2".into(),
                    name: "ping".into(),
                    arguments: json!({}),
                    thought_signatures: vec!["gem-recent".into()],
                },
            ]),
            Message::tool_result("tc2", Some("ping".into()), json!({"ok": true}), false),
        ],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(64),
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let summary_provider: Arc<dyn LlmProvider> = Arc::new(AuditProvider::new(Vec::new()));
    let summary_target = test_target("anthropic", "claude-sonnet-4");
    let usage = RequestUsage::default();
    let ctx = CompactionContext {
        profile: &compact_profile,
        summary_profile: &profile,
        summary_provider: &summary_provider,
        summary_target: &summary_target,
        context_store: Some(store.as_ref()),
        checkpoints: None,
        usage: &usage,
    };

    let (prepared, _) =
        prepare_compacted_request(&compact_req, &ctx, Some(300), &CancellationToken::new())
            .await
            .unwrap();

    assert!(prepared
        .messages
        .iter()
        .any(|m| m.cache_control == Some(CacheControl::Ephemeral)));
    let recent_assistant = prepared
        .messages
        .iter()
        .find(|m| m.role == Role::Assistant)
        .expect("recent assistant preserved");
    assert!(recent_assistant.content.contains(&ContentBlock::Reasoning {
        text: "recent thought".into(),
        signature: Some("sig-recent".into()),
    }));
    assert!(recent_assistant
        .content
        .contains(&ContentBlock::RedactedReasoning {
            data: "redacted-recent".into(),
        }));
    assert!(recent_assistant.content.contains(&ContentBlock::ToolCall {
        id: "tc2".into(),
        name: "ping".into(),
        arguments: json!({}),
        thought_signatures: vec!["gem-recent".into()],
    }));
}

#[tokio::test]
async fn compaction_checkpoints_reuse_summary_across_steps_without_duplicate_archives() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ContextStore::open(dir.path().join("ctx")).unwrap());
    let tight_profile = anthropic_profile(420);
    let summary_profile = anthropic_profile(200_000);

    let provider = Arc::new(AuditProvider::new(vec![
        Ok(vec![
            ModelEvent::ToolCallEnd {
                id: "tc1".into(),
                name: "ping".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ]),
        Ok(vec![
            ModelEvent::TextStart { id: "t2".into() },
            ModelEvent::TextDelta {
                id: "t2".into(),
                delta: "final answer".into(),
            },
            ModelEvent::TextEnd { id: "t2".into() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool {
        name: "ping",
        response: json!({ "ok": true }),
    }));

    let mut cfg = AgentLoopConfig::new(
        test_target("anthropic", "claude-sonnet-4"),
        "anthropic:claude-sonnet-4",
        tight_profile,
    );
    cfg.max_output_tokens = Some(64);
    cfg.summary_profile = Some(summary_profile);
    cfg.context_store = Some(Arc::clone(&store));

    let agent = AgentLoop::new(provider.clone(), tools, cfg);
    let (tx, _rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);

    let history = vec![
        Message::user_text("old question ".repeat(90)),
        Message::assistant(vec![ContentBlock::Text {
            text: "old answer ".repeat(90),
        }]),
        Message::user_text("current question"),
    ];

    let result = agent
        .run_turn(
            history,
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(result.steps, 2);
    assert_eq!(provider.summary_calls.load(Ordering::SeqCst), 1);

    let history_files: Vec<_> = std::fs::read_dir(store.root().join("history"))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert_eq!(history_files.len(), 1);
}

#[tokio::test]
async fn compaction_propagates_auth_and_cancel_errors_and_falls_back_on_incomplete_or_overflow() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ContextStore::open(dir.path().join("ctx")).unwrap());
    let profile = anthropic_profile(420);
    let summary_profile = anthropic_profile(200_000);
    let target = test_target("anthropic", "claude-sonnet-4");

    let req = ModelRequest {
        target: target.clone(),
        system: vec![SystemBlock::new("sys")],
        messages: vec![
            Message::user_text("old ".repeat(120)),
            Message::assistant(vec![ContentBlock::Text {
                text: "reply ".repeat(120),
            }]),
            Message::user_text("now"),
        ],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(64),
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };
    let usage = RequestUsage::default();

    // Non-overflow auth error propagates directly instead of becoming ContextExceeded.
    let auth_provider: Arc<dyn LlmProvider> = Arc::new(
        AuditProvider::new(Vec::new())
            .with_summary_behavior(SummaryBehavior::Err(LlmError::Auth("bad key".into()))),
    );
    let ctx = CompactionContext {
        profile: &profile,
        summary_profile: &summary_profile,
        summary_provider: &auth_provider,
        summary_target: &target,
        context_store: Some(store.as_ref()),
        checkpoints: None,
        usage: &usage,
    };
    let err = prepare_compacted_request(&req, &ctx, Some(280), &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(err, AgentLoopError::Llm(LlmError::Auth(_))));

    // Cancelled token propagates AgentLoopError::Cancelled.
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let err = prepare_compacted_request(&req, &ctx, Some(280), &cancelled)
        .await
        .unwrap_err();
    assert!(matches!(err, AgentLoopError::Cancelled));

    // Non-Stop summary finish reason triggers IncompleteSummary -> archived fallback summary.
    let truncated_provider: Arc<dyn LlmProvider> = Arc::new(
        AuditProvider::new(Vec::new())
            .with_summary_behavior(SummaryBehavior::Ok("cut off".into(), FinishReason::Length)),
    );
    let ctx_trunc = CompactionContext {
        summary_provider: &truncated_provider,
        ..ctx
    };
    let (prepared, _) =
        prepare_compacted_request(&req, &ctx_trunc, Some(280), &CancellationToken::new())
            .await
            .unwrap();
    let marker_text = match &prepared.messages[0].content[0] {
        ContentBlock::Text { text } => text.as_str(),
        other => panic!("expected marker text, got {other:?}"),
    };
    assert!(marker_text
        .contains("Earlier work is archived. Recover details with context_grep and context_read."));

    // Overflow summary error also falls back cleanly.
    let overflow_provider: Arc<dyn LlmProvider> = Arc::new(
        AuditProvider::new(Vec::new()).with_summary_behavior(SummaryBehavior::Err(
            LlmError::Provider {
                code: Some(400),
                message: "prompt is too long for context window".into(),
            },
        )),
    );
    let ctx_over = CompactionContext {
        summary_provider: &overflow_provider,
        ..ctx
    };
    let (prepared_over, _) =
        prepare_compacted_request(&req, &ctx_over, Some(280), &CancellationToken::new())
            .await
            .unwrap();
    let marker_over = match &prepared_over.messages[0].content[0] {
        ContentBlock::Text { text } => text.as_str(),
        other => panic!("expected marker text, got {other:?}"),
    };
    assert!(marker_over
        .contains("Earlier work is archived. Recover details with context_grep and context_read."));

    // summarize_within_window_with_timeout rejects hung provider calls cleanly.
    let hanging = AuditProvider::new(Vec::new()).with_summary_behavior(SummaryBehavior::Hang);
    let timeout_err = summarize_within_window_with_timeout(
        &hanging,
        &target,
        &profile,
        &summary_profile,
        "transcript",
        Some(128),
        Duration::from_millis(30),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(timeout_err, AgentLoopError::RequestTimeout { .. }));
}

#[tokio::test]
async fn reasoning_effort_max_cache_key_tool_filter_context_report_and_overflow_guard() {
    let provider = Arc::new(AuditProvider::new(vec![Ok(vec![
        ModelEvent::TextStart { id: "t1".into() },
        ModelEvent::TextDelta {
            id: "t1".into(),
            delta: "hi".into(),
        },
        ModelEvent::TextEnd { id: "t1".into() },
        ModelEvent::Usage(TokenUsage {
            input_tokens: 120,
            output_tokens: 15,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            reasoning_tokens: 0,
        }),
        ModelEvent::Finish {
            reason: FinishReason::Stop,
        },
    ])]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool {
        name: "alpha",
        response: json!({}),
    }));
    tools.register(Arc::new(EchoTool {
        name: "beta",
        response: json!({}),
    }));

    let reports: Arc<std::sync::Mutex<Vec<ContextRequestReport>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let reports_hook = Arc::clone(&reports);

    let mut cfg = AgentLoopConfig::new(
        test_target("openai", "gpt-5"),
        "openai:gpt-5",
        openai_profile(),
    );
    cfg.reasoning_effort = Some(ReasoningEffort::Max);
    cfg.cache_key_seed = Some("proj-seed".into());
    cfg.active_tools_filter = Some(Arc::new(|specs: &[ToolSpec]| {
        specs
            .iter()
            .filter(|s| s.name == "alpha")
            .cloned()
            .collect()
    }));
    cfg.on_context_report = Some(Arc::new(move |report| {
        reports_hook.lock().unwrap().push(report);
    }));

    let agent = AgentLoop::new(provider.clone(), tools, cfg);
    let (tx, _rx) = mpsc::channel(32);
    let sink = ChannelEventSink::new(tx);
    let turn = TurnOptions {
        stable_system: "stable instructions".into(),
        dynamic_system: "dynamic context".into(),
        ..Default::default()
    };

    agent
        .run_turn(
            vec![Message::user_text("hello")],
            turn,
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let sent = provider.requests.lock().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].reasoning_effort, Some(ReasoningEffort::Max));
    assert!(sent[0]
        .prompt_cache_key
        .as_deref()
        .is_some_and(|k| k.starts_with("codeberg-")));
    let tool_names: Vec<&str> = sent[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tool_names, vec!["alpha"]);

    {
        let captured_reports = reports.lock().unwrap();
        assert_eq!(captured_reports.len(), 1);
        assert_eq!(captured_reports[0].model, "openai:gpt-5");
        assert_eq!(
            captured_reports[0].usage.as_ref().and_then(|u| u.input),
            Some(120)
        );
    }

    // Without context_store, overflow error must not retry.
    let overflow_provider = Arc::new(AuditProvider::new(vec![Err(LlmError::Provider {
        code: Some(400),
        message: "context length exceeded".into(),
    })]));
    let cfg_no_store = AgentLoopConfig::new(
        test_target("openai", "gpt-5"),
        "openai:gpt-5",
        openai_profile(),
    );
    let agent_no_store =
        AgentLoop::new(overflow_provider.clone(), ToolRegistry::new(), cfg_no_store);
    let (tx2, _rx2) = mpsc::channel(16);
    let sink2 = ChannelEventSink::new(tx2);
    let err = agent_no_store
        .run_turn(
            vec![Message::user_text("too big")],
            TurnOptions::default(),
            &sink2,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.is_context_overflow());
    assert_eq!(overflow_provider.stream_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn tool_calls_execute_on_stop_finish_reason_and_sleep_agent_ends_turn() {
    // 1. Provider emits tool call with FinishReason::Stop -> tool must still execute.
    let provider = Arc::new(AuditProvider::new(vec![
        Ok(vec![
            ModelEvent::ToolCallEnd {
                id: "tc1".into(),
                name: "ping".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
        Ok(vec![
            ModelEvent::TextStart { id: "t2".into() },
            ModelEvent::TextDelta {
                id: "t2".into(),
                delta: "after tool".into(),
            },
            ModelEvent::TextEnd { id: "t2".into() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool {
        name: "ping",
        response: json!({ "pong": true }),
    }));
    let cfg = AgentLoopConfig::new(
        test_target("openai", "gpt-5"),
        "openai:gpt-5",
        openai_profile(),
    );
    let agent = AgentLoop::new(provider.clone(), tools, cfg);
    let (tx, _rx) = mpsc::channel(32);
    let sink = ChannelEventSink::new(tx);
    let res = agent
        .run_turn(
            vec![Message::user_text("go")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(res.steps, 2);
    assert_eq!(res.text, "after tool");

    // 2. sleep_agent returning { sleeping: true } stops the turn cleanly after step 1.
    let sleep_provider = Arc::new(AuditProvider::new(vec![
        Ok(vec![
            ModelEvent::ToolCallEnd {
                id: "sl1".into(),
                name: "sleep_agent".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ]),
        Ok(vec![
            ModelEvent::TextDelta {
                id: "never".into(),
                delta: "should not run".into(),
            },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
    ]));
    let mut sleep_tools = ToolRegistry::new();
    sleep_tools.register(Arc::new(EchoTool {
        name: "sleep_agent",
        response: json!({ "sleeping": true }),
    }));
    let sleep_agent = AgentLoop::new(
        sleep_provider.clone(),
        sleep_tools,
        AgentLoopConfig::new(
            test_target("openai", "gpt-5"),
            "openai:gpt-5",
            openai_profile(),
        ),
    );
    let (tx2, _rx2) = mpsc::channel(32);
    let sink2 = ChannelEventSink::new(tx2);
    let sleep_res = sleep_agent
        .run_turn(
            vec![Message::user_text("wait")],
            TurnOptions::default(),
            &sink2,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(sleep_res.steps, 1);
    assert!(!sleep_res.cancelled);
    assert_eq!(sleep_provider.stream_calls.load(Ordering::SeqCst), 1);

    // 3. sleep_agent + run_subagents in the same step continues to step 2.
    let sub_provider = Arc::new(AuditProvider::new(vec![
        Ok(vec![
            ModelEvent::ToolCallEnd {
                id: "sl2".into(),
                name: "sleep_agent".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::ToolCallEnd {
                id: "sub1".into(),
                name: "run_subagents".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ]),
        Ok(vec![
            ModelEvent::TextDelta {
                id: "t2".into(),
                delta: "read subagent report".into(),
            },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ]),
    ]));
    let mut sub_tools = ToolRegistry::new();
    sub_tools.register(Arc::new(EchoTool {
        name: "sleep_agent",
        response: json!({ "sleeping": true }),
    }));
    sub_tools.register(Arc::new(EchoTool {
        name: "run_subagents",
        response: json!({ "reports": [] }),
    }));
    let sub_agent = AgentLoop::new(
        sub_provider,
        sub_tools,
        AgentLoopConfig::new(
            test_target("openai", "gpt-5"),
            "openai:gpt-5",
            openai_profile(),
        ),
    );
    let (tx3, _rx3) = mpsc::channel(32);
    let sink3 = ChannelEventSink::new(tx3);
    let sub_res = sub_agent
        .run_turn(
            vec![Message::user_text("delegate")],
            TurnOptions::default(),
            &sink3,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(sub_res.steps, 2);
    assert_eq!(sub_res.text, "read subagent report");
}

#[tokio::test]
async fn live_stream_drains_buffered_events_on_early_eof_and_step_closes_unclosed_blocks() {
    // 1. LiveModelStream drains buffered Usage event even when stream ends during priming.
    let usage_only_provider = AuditProvider::new(vec![Ok(vec![ModelEvent::Usage(TokenUsage {
        input_tokens: 42,
        output_tokens: 7,
        ..Default::default()
    })])]);
    let req = ModelRequest {
        target: test_target("openai", "gpt-5"),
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
    let cancel = CancellationToken::new();
    let mut live = open_live_stream(
        &usage_only_provider,
        &req,
        ModelLiveness::default(),
        &cancel,
    )
    .await
    .unwrap();
    let first = live.next_event(&cancel).await.unwrap();
    assert!(matches!(first, Some(ModelEvent::Usage(u)) if u.input_tokens == 42));
    assert!(live.next_event(&cancel).await.unwrap().is_none());

    // 2. Missing starts, ToolCallStart/Delta, and unclosed blocks on normal EOF.
    let provider = Arc::new(AuditProvider::new(vec![Ok(vec![
        ModelEvent::ReasoningDelta {
            id: "r1".into(),
            delta: "implicit start reasoning".into(),
        },
        ModelEvent::TextDelta {
            id: "t1".into(),
            delta: "implicit start text".into(),
        },
        ModelEvent::ToolCallStart {
            id: "tc1".into(),
            name: "ping".into(),
        },
        ModelEvent::ToolCallDelta {
            id: "tc1".into(),
            delta: "{\"a\":1}".into(),
        },
        ModelEvent::Finish {
            reason: FinishReason::Stop,
        },
    ])]));

    let agent = AgentLoop::new(
        provider,
        ToolRegistry::new(),
        AgentLoopConfig::new(
            test_target("openai", "gpt-5"),
            "openai:gpt-5",
            openai_profile(),
        ),
    );
    let (tx, mut rx) = mpsc::channel(64);
    let sink = ChannelEventSink::new(tx);
    let result = agent
        .run_turn(
            vec![Message::user_text("stream")],
            TurnOptions::default(),
            &sink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    drop(sink);

    let mut chunks = Vec::new();
    while let Some(chunk) = rx.recv().await {
        chunks.push(chunk);
    }

    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::ReasoningStart { id, .. } if id == "r1")));
    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::ReasoningEnd { id, .. } if id == "r1")));
    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::TextStart { id, .. } if id == "t1")));
    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::TextEnd { id, .. } if id == "t1")));
    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::ToolInputStart { tool_call_id, tool_name, .. } if tool_call_id == "tc1" && tool_name == "ping")));
    assert!(chunks
        .iter()
        .any(|c| matches!(c, UiStreamChunk::ToolInputDelta { tool_call_id, input_text_delta } if tool_call_id == "tc1" && input_text_delta == "{\"a\":1}")));

    let assistant = result
        .messages
        .iter()
        .find(|m| m.role == Role::Assistant)
        .expect("unclosed blocks flushed into assistant message");
    assert!(assistant.content.contains(&ContentBlock::Reasoning {
        text: "implicit start reasoning".into(),
        signature: None,
    }));
    assert!(assistant.content.contains(&ContentBlock::Text {
        text: "implicit start text".into(),
    }));
}

#[test]
fn clock_timezone_title_tag_matching_and_proactive_atomic_nudge_guards() {
    // 1. Clock timezone resolution never emits contradictory "in UTC (UTC-08:00)".
    assert_eq!(
        resolve_local_time_zone(-28_800, Some(":America/Los_Angeles"), None, None),
        "America/Los_Angeles"
    );
    assert_eq!(
        resolve_local_time_zone(
            19_800,
            None,
            Some(Path::new("/usr/share/zoneinfo/posix/Asia/Kolkata")),
            None,
        ),
        "Asia/Kolkata"
    );
    let fallback_non_utc = resolve_local_time_zone(-28_800, None, None, None);
    assert_eq!(fallback_non_utc, "local time");
    let dt = chrono::DateTime::parse_from_rfc3339("2027-01-01T12:00:00-08:00")
        .unwrap()
        .with_timezone(&FixedOffset::west_opt(8 * 3600).unwrap());
    let rendered = clock_context(dt, &fallback_non_utc);
    assert!(rendered.contains("in local time (UTC-08:00)"));
    assert!(!rendered.contains("in UTC (UTC-08:00)"));
    assert_eq!(resolve_local_time_zone(0, None, None, None), "UTC");

    // 2. Title parser rejects mismatched thinking tags and strips matched ones.
    assert_eq!(
        title_from_reply("<think>hidden</reasoning><title>Should Not Parse</title>"),
        None
    );
    assert_eq!(
        title_from_reply("<reasoning>plan</reasoning><title>Matched Title</title>"),
        Some("Matched Title".to_owned())
    );
}

#[tokio::test]
async fn proactive_try_nudge_never_exceeds_max_nudges_under_concurrency() {
    let tracker = ProactiveTracker::new();
    let cfg = ProactiveConfig {
        max_output_tokens: 1_000,
    };
    let mut handles = Vec::new();

    for _ in 0..16 {
        let t = tracker.clone();
        handles.push(tokio::spawn(async move {
            let ids = vec!["job-1".to_owned()];
            evaluate_proactive_sleep(Some(cfg), &t, &ids, Some(&ids))
        }));
    }

    let mut nudges = 0usize;
    let mut sleeps = 0usize;

    for handle in handles {
        match handle.await.unwrap() {
            ProactiveSleepDecision::KeepWorking { .. } => nudges += 1,
            ProactiveSleepDecision::Sleep => sleeps += 1,
            ProactiveSleepDecision::AllFinished { .. } => panic!("unexpected AllFinished"),
        }
    }

    assert_eq!(nudges, MAX_NUDGES);
    assert_eq!(sleeps, 16 - MAX_NUDGES);
}
