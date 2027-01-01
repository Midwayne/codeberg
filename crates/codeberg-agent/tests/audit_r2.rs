//! Regression tests for Round-2 audit polish items in `codeberg-agent`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::agent::{
    prepare_compacted_request, AgentEventSink, AgentLoop, AgentLoopConfig, CompactionContext,
    TurnOptions,
};
use codeberg_agent::budget::{CacheStrategy, ModelProfile, RequestCheckpoints, RequestUsage};
use codeberg_agent::context::ContextStore;
use codeberg_agent::decisions::{validate_value_against_schema, DecisionError};
use codeberg_agent::prompts::{offers_database, McpPromptServer, DBMCP_SERVER_NAME};
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::tools::browser::{worker_environment, BROWSER_WORKER};
use codeberg_agent::tools::codebase::BatchTool;
use codeberg_agent::tools::script::{
    ScriptDispatcher, ScriptReply, ScriptRequest, MAX_SCRIPT_CALLS_IN_FLIGHT,
};
use codeberg_agent::tools::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_agent::worklist::{WorklistEntry, WorklistStore};
use codeberg_llm::{
    CacheControl, ContentBlock, FinishReason, LlmError, LlmProvider, Message, ModelEvent,
    ModelEventStream, ModelRequest, ModelTarget, SystemBlock,
};
use codeberg_mcp::McpServerStatus;
use futures::stream;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::{mpsc, Notify};
use tokio_util::sync::CancellationToken;

struct NoopSink;

#[async_trait]
impl AgentEventSink for NoopSink {
    async fn on_chunk(&self, _chunk: UiStreamChunk) {}
}

struct RecordingProvider {
    turns: Mutex<Vec<Vec<ModelEvent>>>,
    seen: Mutex<Vec<ModelRequest>>,
}

impl RecordingProvider {
    fn new(turns: Vec<Vec<ModelEvent>>) -> Self {
        Self {
            turns: Mutex::new(turns),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<ModelRequest> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait]
impl LlmProvider for RecordingProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        self.seen.lock().unwrap().push(req);
        let mut turns = self.turns.lock().unwrap();
        let events = if turns.is_empty() {
            vec![ModelEvent::Finish {
                reason: FinishReason::Stop,
            }]
        } else {
            turns.remove(0)
        };

        Ok(Box::pin(stream::iter(events.into_iter().map(Ok))))
    }
}

struct StubSummaryProvider {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl LlmProvider for StubSummaryProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Box::pin(stream::iter(vec![
            Ok(ModelEvent::TextStart { id: "s1".into() }),
            Ok(ModelEvent::TextDelta {
                id: "s1".into(),
                delta: "Condensed summary.".into(),
            }),
            Ok(ModelEvent::TextEnd { id: "s1".into() }),
            Ok(ModelEvent::Finish {
                reason: FinishReason::Stop,
            }),
        ])))
    }
}

struct BlockingTool {
    started: mpsc::UnboundedSender<()>,
    release: Arc<Notify>,
    exec_count: Arc<AtomicUsize>,
}

#[async_trait]
impl ToolExecutor for BlockingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "slow_read".to_owned(),
            title: None,
            description: "blocks until released".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
        }
    }

    async fn execute(&self, _args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        self.exec_count.fetch_add(1, Ordering::SeqCst);
        let _ = self.started.send(());
        self.release.notified().await;
        ToolOutcome::ok(json!({ "ok": true }))
    }
}

#[tokio::test]
async fn agent_loop_wires_ephemeral_24h_cache_control_for_openai_profiles() {
    let provider = Arc::new(RecordingProvider::new(vec![vec![
        ModelEvent::TextStart { id: "t1".into() },
        ModelEvent::TextDelta {
            id: "t1".into(),
            delta: "hi".into(),
        },
        ModelEvent::TextEnd { id: "t1".into() },
        ModelEvent::Finish {
            reason: FinishReason::Stop,
        },
    ]]));

    let mut config = AgentLoopConfig::new(
        ModelTarget::new("openai", "gpt-5"),
        "openai:gpt-5",
        ModelProfile {
            provider: "openai".into(),
            model_id: "gpt-5".into(),
            context_window: 128_000,
            working_window: None,
            cache: CacheStrategy::Openai,
        },
    );
    config.cache_key_seed = Some("proj-1".into());

    let runner = AgentLoop::new(provider.clone(), ToolRegistry::new(), config);
    runner
        .run_turn(
            vec![Message::user_text("hello")],
            TurnOptions {
                stable_system: "You are helpful.".into(),
                ..TurnOptions::default()
            },
            &NoopSink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let reqs = provider.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].cache_control, Some(CacheControl::Ephemeral24h));
    assert!(reqs[0].prompt_cache_key.is_some());
}

#[tokio::test]
async fn agent_loop_preserves_canonical_interleaved_thinking_and_redacted_thinking_order() {
    let provider = Arc::new(RecordingProvider::new(vec![
        vec![
            ModelEvent::ReasoningStart { id: "r0".into() },
            ModelEvent::ReasoningDelta {
                id: "r0".into(),
                delta: "Think A".into(),
            },
            ModelEvent::ReasoningEnd {
                id: "r0".into(),
                signature: Some("sig-1".into()),
            },
            ModelEvent::ReasoningStart { id: "r1".into() },
            ModelEvent::ReasoningDelta {
                id: "r1".into(),
                delta: "Think B".into(),
            },
            ModelEvent::ReasoningEnd {
                id: "r1".into(),
                signature: Some("sig-2".into()),
            },
            ModelEvent::RedactedReasoning {
                data: "enc-redacted-1".into(),
                index: Some(1),
            },
            ModelEvent::ToolCallEnd {
                id: "tc1".into(),
                name: "unknown_tool".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            },
            ModelEvent::Finish {
                reason: FinishReason::ToolCalls,
            },
        ],
        vec![
            ModelEvent::TextStart { id: "t1".into() },
            ModelEvent::TextDelta {
                id: "t1".into(),
                delta: "done".into(),
            },
            ModelEvent::TextEnd { id: "t1".into() },
            ModelEvent::Finish {
                reason: FinishReason::Stop,
            },
        ],
    ]));

    let config = AgentLoopConfig::new(
        ModelTarget::new("anthropic", "claude-sonnet-4-6"),
        "anthropic:claude-sonnet-4-6",
        ModelProfile {
            provider: "anthropic".into(),
            model_id: "claude-sonnet-4-6".into(),
            context_window: 200_000,
            working_window: None,
            cache: CacheStrategy::Anthropic,
        },
    );

    let runner = AgentLoop::new(provider.clone(), ToolRegistry::new(), config);
    runner
        .run_turn(
            vec![Message::user_text("check")],
            TurnOptions::default(),
            &NoopSink,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let reqs = provider.requests();
    assert_eq!(reqs.len(), 2);

    let assistant_blocks = &reqs[1].messages[1].content;
    assert_eq!(assistant_blocks.len(), 4);
    assert_eq!(
        assistant_blocks[0],
        ContentBlock::Reasoning {
            text: "Think A".into(),
            signature: Some("sig-1".into()),
        }
    );
    assert_eq!(
        assistant_blocks[1],
        ContentBlock::RedactedReasoning {
            data: "enc-redacted-1".into(),
        }
    );
    assert_eq!(
        assistant_blocks[2],
        ContentBlock::Reasoning {
            text: "Think B".into(),
            signature: Some("sig-2".into()),
        }
    );
    assert!(matches!(
        &assistant_blocks[3],
        ContentBlock::ToolCall { id, .. } if id == "tc1"
    ));
}

#[tokio::test]
async fn compaction_restores_checkpoint_before_clearing_so_post_compaction_steps_stay_within_budget(
) {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ContextStore::open(dir.path().join("ctx")).unwrap());
    let checkpoints = RequestCheckpoints::new(Arc::clone(&store), "test-policy");
    let summary_calls = Arc::new(AtomicUsize::new(0));
    let summary_provider: Arc<dyn LlmProvider> = Arc::new(StubSummaryProvider {
        calls: Arc::clone(&summary_calls),
    });
    let summary_target = ModelTarget::new("anthropic", "claude-haiku-4-5");
    let profile = ModelProfile {
        provider: "anthropic".into(),
        model_id: "claude-sonnet-4-6".into(),
        context_window: 8_000,
        working_window: None,
        cache: CacheStrategy::None,
    };

    let huge_output = "x".repeat(24_000);
    let mut messages = vec![
        Message::user_text("Turn 1 question"),
        Message::assistant(vec![ContentBlock::ToolCall {
            id: "c1".into(),
            name: "read".into(),
            arguments: json!({}),
            thought_signatures: Vec::new(),
        }]),
        Message::tool_result(
            "c1",
            Some("read".into()),
            json!({ "text": huge_output }),
            false,
        ),
        Message::assistant(vec![ContentBlock::Text {
            text: "a".repeat(20_000),
        }]),
        Message::user_text("Turn 2 follow-up"),
    ];

    let req1 = ModelRequest {
        target: ModelTarget::new("anthropic", "claude-sonnet-4-6"),
        system: vec![SystemBlock::new("System prompt.")],
        messages: messages.clone(),
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(1_000),
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let usage = RequestUsage::default();
    let ctx = CompactionContext {
        profile: &profile,
        summary_profile: &profile,
        summary_provider: &summary_provider,
        summary_target: &summary_target,
        context_store: Some(store.as_ref()),
        checkpoints: Some(&checkpoints),
        usage: &usage,
    };

    let _ = prepare_compacted_request(&req1, &ctx, None, &CancellationToken::new())
        .await
        .unwrap();
    let first_summary_calls = summary_calls.load(Ordering::SeqCst);
    assert!(
        first_summary_calls >= 1,
        "first step should compact and save checkpoint"
    );

    // Step 2 adds a small current-turn tool call/result on top of the already-compacted history.
    let small_recent = "recent-tool-output-".repeat(20);
    messages.push(Message::assistant(vec![ContentBlock::ToolCall {
        id: "c2".into(),
        name: "read".into(),
        arguments: json!({}),
        thought_signatures: Vec::new(),
    }]));
    messages.push(Message::tool_result(
        "c2",
        Some("read".into()),
        json!({ "text": small_recent }),
        false,
    ));

    let req2 = ModelRequest { messages, ..req1 };

    let tool_spill_dir = store.root().join("tool-outputs");
    let spills_before = fs::read_dir(&tool_spill_dir)
        .map(|it| it.count())
        .unwrap_or(0);

    let (prepared2, _) = prepare_compacted_request(&req2, &ctx, None, &CancellationToken::new())
        .await
        .unwrap();

    let spills_after = fs::read_dir(&tool_spill_dir)
        .map(|it| it.count())
        .unwrap_or(0);

    assert_eq!(
        summary_calls.load(Ordering::SeqCst),
        first_summary_calls,
        "post-compaction step must reuse checkpoint without re-compacting"
    );
    assert_eq!(
        spills_after, spills_before,
        "restoring checkpoint first must prevent re-spilling already-compacted tool results"
    );

    let rendered = serde_json::to_string(&prepared2.messages).unwrap();
    assert!(
        rendered.contains(&small_recent),
        "current-turn tool output must not be cleared when restored prompt is under budget"
    );
}

#[test]
fn decision_schema_validator_caps_exponential_ref_allof_dag_and_multiple_of_overflow() {
    let mut defs = serde_json::Map::new();
    defs.insert("n0".to_owned(), json!({ "type": "object" }));

    for level in 1..=30 {
        let prev = format!("#/$defs/n{}", level - 1);
        defs.insert(
            format!("n{level}"),
            json!({
                "allOf": [
                    { "$ref": prev },
                    { "$ref": prev }
                ]
            }),
        );
    }

    let adversarial = json!({
        "$defs": defs,
        "$ref": "#/$defs/n30"
    });

    let err = validate_value_against_schema(&json!({}), &adversarial).unwrap_err();
    assert!(matches!(err, DecisionError::SchemaInvalid(msg) if msg.contains("budget")));

    let overflow_schema = json!({
        "type": "number",
        "multipleOf": 1e-308
    });
    let err = validate_value_against_schema(&json!(1e308), &overflow_schema).unwrap_err();
    assert!(matches!(err, DecisionError::SchemaInvalid(msg) if msg.contains("multiple")));
}

#[tokio::test]
async fn script_dispatcher_cancels_queued_call_waiting_on_semaphore() {
    let (started_tx, mut started_rx) = mpsc::unbounded_channel();
    let release = Arc::new(Notify::new());
    let exec_count = Arc::new(AtomicUsize::new(0));

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(BlockingTool {
        started: started_tx,
        release: Arc::clone(&release),
        exec_count: Arc::clone(&exec_count),
    }));

    let allowed = BTreeSet::from(["slow_read".to_owned()]);
    let dispatcher = Arc::new(ScriptDispatcher::new(
        registry,
        allowed,
        ToolCallContext::minimal("root-call", CancellationToken::new()),
    ));

    // Saturate all semaphore permits.
    let mut holders = Vec::new();
    for idx in 1..=(MAX_SCRIPT_CALLS_IN_FLIGHT as i64) {
        let d = Arc::clone(&dispatcher);
        holders.push(tokio::spawn(async move {
            d.dispatch(ScriptRequest {
                id: idx,
                tool: "slow_read".into(),
                args: json!({}),
            })
            .await
        }));
    }

    for _ in 0..MAX_SCRIPT_CALLS_IN_FLIGHT {
        started_rx.recv().await.unwrap();
    }

    // Spawn an extra call that blocks on self.gate.acquire().
    let queued_id = (MAX_SCRIPT_CALLS_IN_FLIGHT as i64) + 1;
    let queued_dispatcher = Arc::clone(&dispatcher);
    let queued = tokio::spawn(async move {
        queued_dispatcher
            .dispatch(ScriptRequest {
                id: queued_id,
                tool: "slow_read".into(),
                args: json!({}),
            })
            .await
    });

    tokio::time::sleep(Duration::from_millis(20)).await;
    dispatcher.cancel();

    let reply = tokio::time::timeout(Duration::from_secs(1), queued)
        .await
        .expect("queued dispatch should exit immediately on cancel")
        .unwrap();

    assert_eq!(
        reply,
        ScriptReply::err(queued_id, "script execution cancelled"),
        "cancelled waiter must not block until permit release"
    );
    assert_eq!(
        exec_count.load(Ordering::SeqCst),
        MAX_SCRIPT_CALLS_IN_FLIGHT
    );

    release.notify_waiters();
    for holder in holders {
        let _ = holder.await;
    }
}

#[test]
fn batch_tool_omits_enum_when_no_batchable_tools_exist() {
    let empty_spec = BatchTool::new(ToolRegistry::new()).spec();
    let tool_prop = &empty_spec.input_schema["properties"]["calls"]["items"]["properties"]["tool"];
    assert!(tool_prop.get("enum").is_none());

    let (started_tx, _started_rx) = mpsc::unbounded_channel();
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(BlockingTool {
        started: started_tx,
        release: Arc::new(Notify::new()),
        exec_count: Arc::new(AtomicUsize::new(0)),
    }));
    let populated_spec = BatchTool::new(reg).spec();
    let populated_prop =
        &populated_spec.input_schema["properties"]["calls"]["items"]["properties"]["tool"];
    assert_eq!(populated_prop["enum"], json!(["slow_read"]));
}

#[cfg(unix)]
#[tokio::test]
async fn worklist_canonicalizes_deepest_existing_ancestor_across_symlink_paths() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let real_parent = dir.path().join("real");
    let link_parent = dir.path().join("link");
    fs::create_dir_all(&real_parent).unwrap();
    symlink(&real_parent, &link_parent).unwrap();

    // Neither `nested/sessions` nor `.worklists` exists yet.
    let via_real =
        WorklistStore::for_session(real_parent.join("nested/sessions"), "sess-1").unwrap();
    let via_link =
        WorklistStore::for_session(link_parent.join("nested/sessions"), "sess-1").unwrap();

    via_link
        .update(|data| {
            data.entries.push(WorklistEntry {
                id: "w1".into(),
                text: "check locks".into(),
                tags: None,
                created_at: "2027-01-01T00:00:00Z".into(),
                by: None,
                retired: None,
            });
            Ok(())
        })
        .await
        .unwrap();

    let snapshot = via_real.read().await.unwrap();
    assert_eq!(snapshot.entries.len(), 1);
    assert_eq!(snapshot.entries[0].id, "w1");
}

#[test]
fn database_prompt_uses_canonical_mcp_dbmcp_server_name() {
    assert_eq!(DBMCP_SERVER_NAME, codeberg_mcp::DBMCP_SERVER_NAME);

    let server = McpPromptServer {
        name: DBMCP_SERVER_NAME.to_owned(),
        status: McpServerStatus::Connected { tool_count: 1 },
        tools: Vec::new(),
        catalog_dir: None,
    };
    assert!(offers_database(&[server]));
}

#[test]
fn browser_config_and_worker_support_google_and_gemini_with_gemini_api_key_fallback() {
    let mut env = BTreeMap::new();
    env.insert("GEMINI_API_KEY".to_owned(), "gem-fallback-key".to_owned());

    let google_env = worker_environment(&env, "google");
    assert_eq!(
        google_env
            .get("GOOGLE_GENERATIVE_AI_API_KEY")
            .map(String::as_str),
        Some("gem-fallback-key")
    );
    assert_eq!(
        google_env.get("GEMINI_API_KEY").map(String::as_str),
        Some("gem-fallback-key")
    );

    let gemini_env = worker_environment(&env, "gemini");
    assert_eq!(
        gemini_env
            .get("GOOGLE_GENERATIVE_AI_API_KEY")
            .map(String::as_str),
        Some("gem-fallback-key")
    );

    assert!(BROWSER_WORKER.contains("provider in ('google', 'gemini')"));
    assert!(BROWSER_WORKER.contains("GEMINI_API_KEY"));
}
