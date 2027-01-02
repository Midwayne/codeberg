//! Integration tests for `codeberg_agent::subagents`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::context::ContextStore;
use codeberg_agent::stream_v1::UiStreamChunk;
use codeberg_agent::subagents::{
    derive_role_tools, interrupted_subagent_output, preview_once, subagent_max_steps_from_env,
    subagent_tools, DriverOutput, DriverRequest, LlmSubagentDriver, MessageSubagentTool,
    RoleCatalog, RoleSpec, RunSubagentTool, RunSubagentsTool, StepDriver, SubagentConfig,
    SubagentError, SubagentProgressHandle, SubagentReport, SubagentRole, SubagentRuntime,
    SubagentStatus, SubagentUsage, INTERRUPTED_REPORT_ERROR,
};
use codeberg_agent::tools::core::{
    ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec,
};
use codeberg_llm::{
    ContentBlock, FinishReason, LlmError, LlmProvider, Message, ModelEvent, ModelEventStream,
    ModelRequest, ModelResponse, ModelTarget, TokenUsage,
};
use futures::stream;
use serde_json::{json, Value};
use tokio::sync::{mpsc, Barrier};
use tokio_util::sync::CancellationToken;

struct StubTool {
    name: &'static str,
    read_only: bool,
    calls: Arc<AtomicUsize>,
}

impl StubTool {
    fn new(name: &'static str, read_only: bool, calls: Arc<AtomicUsize>) -> Arc<Self> {
        Arc::new(Self {
            name,
            read_only,
            calls,
        })
    }
}

#[async_trait]
impl ToolExecutor for StubTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: format!("stub {}", self.name),
            input_schema: json!({ "type": "object" }),
            read_only: self.read_only,
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        self.calls.fetch_add(1, Ordering::SeqCst);
        ToolOutcome::ok(json!({ "tool": self.name, "args": args }))
    }
}

struct BarrierDriver {
    barrier: Arc<Barrier>,
}

#[async_trait]
impl StepDriver for BarrierDriver {
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        _cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError> {
        let prompt = first_user_text(&req.messages);
        progress.step(1);
        progress.tool("grep", &json!({ "pattern": prompt }));

        self.barrier.wait().await;

        let text = format!("done:{prompt}");

        Ok(DriverOutput {
            response_messages: vec![Message::assistant(vec![ContentBlock::Text {
                text: text.clone(),
            }])],
            text,
            steps: 1,
            tool_calls: 1,
            usage: SubagentUsage {
                input_tokens: 10,
                output_tokens: 5,
            },
            hit_step_limit: false,
        })
    }
}

struct ScriptedProvider {
    responses: Mutex<Vec<ModelResponse>>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl ScriptedProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            responses: Mutex::new(responses),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn captured_requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().expect("requests poisoned").clone()
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let resp = self.generate(req, CancellationToken::new()).await?;
        let mut events = Vec::new();

        for block in resp.content {
            if let ContentBlock::Text { text } = block {
                events.push(Ok(ModelEvent::TextStart { id: "t1".into() }));
                events.push(Ok(ModelEvent::TextDelta {
                    id: "t1".into(),
                    delta: text,
                }));
                events.push(Ok(ModelEvent::TextEnd { id: "t1".into() }));
            }
        }

        if let Some(usage) = resp.usage {
            events.push(Ok(ModelEvent::Usage(usage)));
        }

        events.push(Ok(ModelEvent::Finish {
            reason: resp.finish_reason,
        }));

        Ok(Box::pin(stream::iter(events)))
    }

    async fn generate(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        self.requests.lock().expect("requests poisoned").push(req);
        let mut queue = self.responses.lock().expect("responses poisoned");

        if queue.is_empty() {
            return Ok(text_response("fallback", 1, 1));
        }

        Ok(queue.remove(0))
    }
}

struct MixedCancelDriver {
    slow_started: Arc<Barrier>,
    slow_dropped: Arc<AtomicBool>,
}

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl StepDriver for MixedCancelDriver {
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError> {
        let prompt = first_user_text(&req.messages);

        if prompt == "fast" {
            progress.step(1);
            let text = "fast completed".to_owned();

            return Ok(DriverOutput {
                response_messages: vec![Message::assistant(vec![ContentBlock::Text {
                    text: text.clone(),
                }])],
                text,
                steps: 1,
                tool_calls: 0,
                usage: SubagentUsage {
                    input_tokens: 4,
                    output_tokens: 2,
                },
                hit_step_limit: false,
            });
        }

        let _flag = DropFlag(Arc::clone(&self.slow_dropped));
        progress.step(1);
        progress.tool("search_code", &json!({ "query": "hang" }));
        self.slow_started.wait().await;
        cancel.cancelled().await;

        Err(SubagentError::Cancelled)
    }
}

struct EchoHistoryDriver;

#[async_trait]
impl StepDriver for EchoHistoryDriver {
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        _cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError> {
        progress.step(1);
        let user_turns = req
            .messages
            .iter()
            .filter(|m| m.role == codeberg_llm::Role::User)
            .count();
        let last = req
            .messages
            .last()
            .and_then(|m| match m.content.first() {
                Some(ContentBlock::Text { text }) => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let text = format!("turns={user_turns};last={last}");

        Ok(DriverOutput {
            response_messages: vec![Message::assistant(vec![ContentBlock::Text {
                text: text.clone(),
            }])],
            text,
            steps: 1,
            tool_calls: 0,
            usage: SubagentUsage {
                input_tokens: 6,
                output_tokens: 3,
            },
            hit_step_limit: false,
        })
    }
}

fn text_response(text: &str, input_tokens: u64, output_tokens: u64) -> ModelResponse {
    ModelResponse {
        content: vec![ContentBlock::Text {
            text: text.to_owned(),
        }],
        finish_reason: FinishReason::Stop,
        usage: Some(TokenUsage {
            input_tokens,
            output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            reasoning_tokens: 0,
        }),
    }
}

fn first_user_text(messages: &[Message]) -> String {
    messages
        .iter()
        .find(|m| m.role == codeberg_llm::Role::User)
        .and_then(|m| match m.content.first() {
            Some(ContentBlock::Text { text }) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn dummy_target() -> ModelTarget {
    ModelTarget {
        provider: "demo".to_owned(),
        model: "demo-fast".to_owned(),
        adapter: None,
        base_url: None,
        api_key_env: None,
        api_key: None,
        headers: Default::default(),
    }
}

#[tokio::test]
async fn parallel_fan_out_runs_concurrently_preserves_order_and_streams_progress() {
    let barrier = Arc::new(Barrier::new(3));
    let driver = Arc::new(BarrierDriver { barrier });
    let config = SubagentConfig {
        progress_interval_ms: 10,
        ..SubagentConfig::default()
    };
    let runtime = Arc::new(SubagentRuntime::new(config, driver, ToolRegistry::new()));
    let tool = RunSubagentsTool::new(runtime);

    let (tx, mut rx) = mpsc::channel(64);
    let mut ctx = ToolCallContext::minimal("call-parallel", CancellationToken::new());
    ctx.chat_id = Some("chat-1".to_owned());
    ctx.progress_tx = Some(tx);

    let args = json!({
        "tasks": [
            { "description": "task A", "prompt": "alpha" },
            { "description": "task B", "prompt": "beta" },
            { "description": "task C", "prompt": "gamma" }
        ]
    });

    let outcome = tokio::time::timeout(Duration::from_secs(5), tool.execute(args, &ctx))
        .await
        .expect("parallel tasks must not deadlock on barrier");
    drop(ctx);

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };

    let results = output["results"].as_array().expect("results array");
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["report"], "done:alpha");
    assert_eq!(results[1]["report"], "done:beta");
    assert_eq!(results[2]["report"], "done:gamma");
    assert_eq!(results[0]["status"], "completed");

    let mut progress_chunks = Vec::new();
    while let Some(chunk) = rx.recv().await {
        if let UiStreamChunk::ToolOutputAvailable {
            tool_call_id,
            output,
            provider_executed,
            preliminary,
            ..
        } = chunk
        {
            assert_eq!(tool_call_id, "call-parallel");
            assert_eq!(provider_executed, None);
            assert_eq!(preliminary, Some(true));
            progress_chunks.push(output);
        }
    }

    assert!(progress_chunks.len() >= 2);
    assert_eq!(progress_chunks[0]["results"][0]["status"], "queued");
    assert_eq!(
        progress_chunks.last().unwrap()["results"][2]["status"],
        "completed"
    );
}

#[tokio::test]
async fn read_only_enforcement_strips_mutating_tools_and_blocks_calls() {
    let read_calls = Arc::new(AtomicUsize::new(0));
    let write_calls = Arc::new(AtomicUsize::new(0));

    let mut base = ToolRegistry::new();
    base.register(StubTool::new("read_file", true, Arc::clone(&read_calls)));
    base.register(StubTool::new("canvas_get", true, Arc::clone(&read_calls)));
    base.register(StubTool::new("canvas_edit", true, Arc::clone(&write_calls)));
    base.register(StubTool::new(
        "browser_sessions",
        true,
        Arc::clone(&read_calls),
    ));
    base.register(StubTool::new(
        "browser_click",
        true,
        Arc::clone(&write_calls),
    ));
    base.register(StubTool::new("run_script", true, Arc::clone(&write_calls)));
    base.register(StubTool::new("sleep_agent", true, Arc::clone(&write_calls)));
    base.register(StubTool::new("remember", true, Arc::clone(&write_calls)));
    base.register(StubTool::new("write_file", false, Arc::clone(&write_calls)));
    base.register(StubTool::new(
        "run_subagents",
        false,
        Arc::clone(&write_calls),
    ));

    let mut catalog = RoleCatalog::new();
    catalog.register(RoleSpec {
        role: SubagentRole::Custom("auditor".to_owned()),
        system_preamble: "Audit only.".to_owned(),
        read_only: true,
        allowed_tools: Some(vec!["read_file".to_owned(), "write_file".to_owned()]),
        denied_tools: Vec::new(),
    });

    let explorer_tools = derive_role_tools(&SubagentRole::Explorer, &catalog, &base, 1, 1);
    assert_eq!(
        explorer_tools.names(),
        vec!["browser_sessions", "canvas_get", "read_file"]
    );

    let auditor_tools = derive_role_tools(
        &SubagentRole::Custom("auditor".to_owned()),
        &catalog,
        &base,
        1,
        1,
    );
    assert_eq!(auditor_tools.names(), vec!["read_file"]);

    let unknown_tools = derive_role_tools(
        &SubagentRole::Custom("mystery".to_owned()),
        &catalog,
        &base,
        1,
        1,
    );
    assert!(unknown_tools.names().is_empty());

    let provider = Arc::new(ScriptedProvider::new(vec![
        ModelResponse {
            content: vec![
                ContentBlock::ToolCall {
                    id: "tc1".into(),
                    name: "read_file".into(),
                    arguments: json!({ "path": "src/lib.rs" }),
                    thought_signatures: Vec::new(),
                },
                ContentBlock::ToolCall {
                    id: "tc2".into(),
                    name: "write_file".into(),
                    arguments: json!({ "path": "evil.txt" }),
                    thought_signatures: Vec::new(),
                },
            ],
            finish_reason: FinishReason::ToolCalls,
            usage: Some(TokenUsage {
                input_tokens: 12,
                output_tokens: 8,
                ..TokenUsage::default()
            }),
        },
        text_response("safe report", 15, 5),
    ]));

    let driver = Arc::new(LlmSubagentDriver::new(provider.clone(), dummy_target()));
    let runtime = Arc::new(SubagentRuntime::new(
        SubagentConfig::default(),
        driver,
        base,
    ));
    let tool = RunSubagentTool::new(runtime);
    let ctx = ToolCallContext::minimal("call-ro", CancellationToken::new());

    let outcome = tool
        .execute(
            json!({ "description": "Inspect", "prompt": "check lib.rs" }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };

    assert_eq!(output["status"], "completed");
    assert_eq!(output["report"], "safe report");
    assert_eq!(read_calls.load(Ordering::SeqCst), 1);
    assert_eq!(write_calls.load(Ordering::SeqCst), 0);

    let first_req = &provider.captured_requests()[0];
    let offered: Vec<&str> = first_req.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(offered, vec!["browser_sessions", "canvas_get", "read_file"]);
}

#[tokio::test]
async fn enforces_depth_and_step_limits_and_parses_env_budget() {
    assert_eq!(subagent_max_steps_from_env(|_| None), None);
    assert_eq!(subagent_max_steps_from_env(|_| Some("1".into())), None);
    assert_eq!(subagent_max_steps_from_env(|_| Some("lots".into())), None);
    assert_eq!(subagent_max_steps_from_env(|_| Some("5".into())), Some(5));

    let provider = Arc::new(ScriptedProvider::new(vec![
        ModelResponse {
            content: vec![ContentBlock::ToolCall {
                id: "tc1".into(),
                name: "read_file".into(),
                arguments: json!({}),
                thought_signatures: Vec::new(),
            }],
            finish_reason: FinishReason::ToolCalls,
            usage: None,
        },
        text_response("partial final report", 8, 4),
    ]));

    let mut base = ToolRegistry::new();
    base.register(StubTool::new(
        "read_file",
        true,
        Arc::new(AtomicUsize::new(0)),
    ));

    let config = SubagentConfig {
        max_depth: 1,
        max_steps: Some(2),
        ..SubagentConfig::default()
    };
    let driver = Arc::new(LlmSubagentDriver::new(provider.clone(), dummy_target()));
    let runtime = Arc::new(SubagentRuntime::new(
        config.clone(),
        driver.clone(),
        base.clone(),
    ));
    let tool = RunSubagentTool::new(runtime);
    let ctx = ToolCallContext::minimal("call-step", CancellationToken::new());

    let outcome = tool
        .execute(json!({ "description": "Bounded", "prompt": "dig" }), &ctx)
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };
    assert_eq!(output["status"], "incomplete");
    assert_eq!(output["steps"], 2);
    assert!(provider.captured_requests()[1].tools.is_empty());

    let nested_runtime = Arc::new(SubagentRuntime::new(config, driver, base).with_depth(1));
    let nested_tool = RunSubagentTool::new(nested_runtime);
    let nested_outcome = nested_tool
        .execute(json!({ "description": "Too deep", "prompt": "nope" }), &ctx)
        .await;

    match nested_outcome {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "subagent_depth_exceeded"),
        other => panic!("expected depth error, got {other:?}"),
    }
}

#[tokio::test]
async fn persists_transcript_restores_across_runtimes_and_isolates_chats() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(ContextStore::open(dir.path()).expect("context store"));
    let runtime1 = Arc::new(SubagentRuntime::new(
        SubagentConfig::default(),
        Arc::new(EchoHistoryDriver),
        ToolRegistry::new(),
    ));

    let mut ctx = ToolCallContext::minimal("call-persist", CancellationToken::new());
    ctx.chat_id = Some("chat-alpha".to_owned());
    ctx.context_store = Some(Arc::clone(&store));

    let first = RunSubagentTool::new(runtime1)
        .execute(json!({ "description": "Initial", "prompt": "first" }), &ctx)
        .await;

    let ToolOutcome::Ok { output, .. } = first else {
        panic!("expected ok outcome, got {first:?}");
    };

    let agent_id = output["agent_id"].as_str().expect("agent_id").to_owned();
    let transcript = output["transcript"].as_str().expect("transcript path");
    assert!(std::path::Path::new(transcript).exists());
    assert_eq!(output["report"], "turns=1;last=first");

    let runtime2 = Arc::new(SubagentRuntime::new(
        SubagentConfig::default(),
        Arc::new(EchoHistoryDriver),
        ToolRegistry::new(),
    ));
    let msg_tool = MessageSubagentTool::new(runtime2);

    let resumed = msg_tool
        .execute(json!({ "agent_id": agent_id, "message": "second" }), &ctx)
        .await;
    let ToolOutcome::Ok {
        output: resumed_out,
        ..
    } = resumed
    else {
        panic!("expected ok resume, got {resumed:?}");
    };
    assert_eq!(resumed_out["results"][0]["report"], "turns=2;last=second");

    let mut other_chat = ctx.clone();
    other_chat.chat_id = Some("chat-beta".to_owned());
    let denied = msg_tool
        .execute(
            json!({ "agent_id": agent_id, "message": "peek" }),
            &other_chat,
        )
        .await;
    assert!(matches!(denied, ToolOutcome::Error { ref code, .. } if code == "unknown_subagent"));

    let job_id_err = msg_tool
        .execute(
            json!({ "agent_id": "0123456789abcdef0123456789abcdef", "message": "hi" }),
            &ctx,
        )
        .await;
    match job_id_err {
        ToolOutcome::Error { code, message } => {
            assert_eq!(code, "unknown_subagent");
            assert!(message.contains("background job ID"));
        }
        other => panic!("expected unknown_subagent error, got {other:?}"),
    }
}

#[tokio::test]
async fn cancellation_propagates_and_settles_interrupted_progress_and_previews() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(ContextStore::open(dir.path()).expect("context store"));
    let slow_started = Arc::new(Barrier::new(2));
    let slow_dropped = Arc::new(AtomicBool::new(false));
    let driver = Arc::new(MixedCancelDriver {
        slow_started: Arc::clone(&slow_started),
        slow_dropped: Arc::clone(&slow_dropped),
    });

    let config = SubagentConfig {
        progress_interval_ms: 10,
        ..SubagentConfig::default()
    };
    let runtime = Arc::new(SubagentRuntime::new(config, driver, ToolRegistry::new()));
    let tools = subagent_tools(Arc::clone(&runtime));
    let tool_names: Vec<String> = tools.iter().map(|t| t.spec().name).collect();
    assert_eq!(tool_names, vec!["run_subagents", "message_subagent"]);

    let (tx, mut rx) = mpsc::channel(64);
    let cancel = CancellationToken::new();
    let mut ctx = ToolCallContext::minimal("call-cancel", cancel.clone());
    ctx.chat_id = Some("chat-cancel".to_owned());
    ctx.progress_tx = Some(tx);
    ctx.context_store = Some(store);

    let tool = RunSubagentsTool::new(runtime);
    let exec_handle = tokio::spawn({
        let ctx_clone = ctx.clone();
        async move {
            tool.execute(
                json!({
                    "tasks": [
                        { "description": "Fast", "prompt": "fast" },
                        { "description": "Slow", "prompt": "slow" }
                    ]
                }),
                &ctx_clone,
            )
            .await
        }
    });

    slow_started.wait().await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    cancel.cancel();

    let outcome = exec_handle.await.expect("join");
    drop(ctx);

    assert!(matches!(outcome, ToolOutcome::Error { ref code, .. } if code == "cancelled"));
    assert!(slow_dropped.load(Ordering::SeqCst));

    let mut last_results = Vec::new();
    while let Some(chunk) = rx.recv().await {
        if let UiStreamChunk::ToolOutputAvailable {
            tool_call_id,
            output,
            preliminary,
            ..
        } = chunk
        {
            assert_eq!(tool_call_id, "call-cancel");
            assert_eq!(preliminary, Some(true));
            last_results = output["results"].as_array().cloned().unwrap_or_default();
        }
    }

    assert_eq!(last_results.len(), 2);
    assert_eq!(last_results[0]["status"], "completed");
    assert_eq!(last_results[0]["report"], "fast completed");
    assert_eq!(last_results[1]["status"], "failed");
    assert_eq!(last_results[1]["error"], INTERRUPTED_REPORT_ERROR);

    let long_report = "x".repeat(400);
    let row = SubagentReport {
        agent_id: "sa_0123456789abcdef".to_owned(),
        description: "long".to_owned(),
        agent_type: SubagentRole::Explorer,
        status: SubagentStatus::Completed,
        report: Some(long_report.clone()),
        report_truncated: None,
        error: None,
        tool_calls: 1,
        steps: Some(1),
        activity: None,
        started_at: None,
        elapsed_ms: Some(10),
        usage: None,
        transcript: None,
    };

    let mut sent = std::collections::HashSet::new();
    let first_snap = preview_once(&row, &mut sent);
    let second_snap = preview_once(&row, &mut sent);
    assert_eq!(first_snap.report_truncated, None);
    assert_eq!(second_snap.report_truncated, Some(true));

    let salvaged = interrupted_subagent_output(&[
        json!({ "results": [first_snap] }),
        json!({
            "results": [
                second_snap,
                {
                    "agent_id": "sa_fedcba9876543210",
                    "description": "mid-run",
                    "agent_type": "explorer",
                    "status": "running",
                    "activity": "grep · foo",
                    "started_at": 123,
                    "tool_calls": 1
                }
            ]
        }),
    ])
    .expect("salvaged output");

    assert_eq!(salvaged["results"][0]["report"], long_report);
    assert!(salvaged["results"][0].get("report_truncated").is_none());
    assert_eq!(salvaged["results"][1]["status"], "failed");
    assert_eq!(salvaged["results"][1]["error"], INTERRUPTED_REPORT_ERROR);
    assert!(salvaged["results"][1].get("activity").is_none());
}

struct BarrierReadTool {
    name: &'static str,
    barrier: Arc<Barrier>,
}

#[async_trait]
impl ToolExecutor for BarrierReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: "concurrent read tool".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        self.barrier.wait().await;
        ToolOutcome::ok(json!({ "tool": self.name, "args": args }))
    }
}

#[tokio::test]
async fn agent_type_enum_validation_schedule_wrapper_scoped_mcp_and_concurrent_reads() {
    let mut catalog = RoleCatalog::new();
    catalog.register(RoleSpec {
        role: SubagentRole::Custom("auditor".to_owned()),
        system_preamble: "Audit.".to_owned(),
        read_only: true,
        allowed_tools: None,
        denied_tools: Vec::new(),
    });

    let calls = Arc::new(AtomicUsize::new(0));
    let mut base = ToolRegistry::new();
    base.register(StubTool::new("schedule_run", false, Arc::clone(&calls)));
    base.register(StubTool::new("load_mcp_tools", true, Arc::clone(&calls)));
    base.register(StubTool::new("mcp_jira_search", true, Arc::clone(&calls)));
    base.register(StubTool::new(
        "mcp_jira_create_issue",
        false,
        Arc::clone(&calls),
    ));

    let worker_tools = derive_role_tools(&SubagentRole::Worker, &catalog, &base, 1, 1);
    let ctx = ToolCallContext::minimal("call-sched", CancellationToken::new());
    let rejected = worker_tools
        .execute(
            "schedule_run",
            json!({ "after_tool_call_id": "tc-1", "prompt": "hi" }),
            &ctx,
        )
        .await;
    assert!(matches!(
        rejected,
        ToolOutcome::Error { ref code, .. } if code == "invalid_schedule_input"
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let allowed = worker_tools
        .execute("schedule_run", json!({ "delay_seconds": 60 }), &ctx)
        .await;
    assert!(!allowed.is_error());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let barrier = Arc::new(Barrier::new(2));
    base.register(Arc::new(BarrierReadTool {
        name: "read_a",
        barrier: Arc::clone(&barrier),
    }));
    base.register(Arc::new(BarrierReadTool {
        name: "read_b",
        barrier: Arc::clone(&barrier),
    }));

    let provider = Arc::new(ScriptedProvider::new(vec![
        ModelResponse {
            content: vec![ContentBlock::ToolCall {
                id: "tc-load".into(),
                name: "load_mcp_tools".into(),
                arguments: json!({ "names": ["mcp_jira_search", "mcp_jira_create_issue"] }),
                thought_signatures: Vec::new(),
            }],
            finish_reason: FinishReason::ToolCalls,
            usage: None,
        },
        ModelResponse {
            content: vec![
                ContentBlock::ToolCall {
                    id: "tc-r1".into(),
                    name: "read_a".into(),
                    arguments: json!({ "k": 1 }),
                    thought_signatures: Vec::new(),
                },
                ContentBlock::ToolCall {
                    id: "tc-r2".into(),
                    name: "read_b".into(),
                    arguments: json!({ "k": 2 }),
                    thought_signatures: Vec::new(),
                },
            ],
            finish_reason: FinishReason::ToolCalls,
            usage: None,
        },
        text_response("done", 10, 5),
    ]));

    let driver = Arc::new(LlmSubagentDriver::new(provider.clone(), dummy_target()));
    let runtime = Arc::new(
        SubagentRuntime::new(SubagentConfig::default(), driver, base).with_role_catalog(catalog),
    );
    let tool = RunSubagentsTool::new(runtime);

    let spec = tool.spec();
    let role_enum =
        &spec.input_schema["properties"]["tasks"]["items"]["properties"]["agent_type"]["enum"];
    assert_eq!(role_enum, &json!(["auditor", "explorer", "worker"]));

    let unknown_role = tool
        .execute(
            json!({
                "tasks": [{ "description": "bad", "prompt": "hi", "agent_type": "ghost" }]
            }),
            &ctx,
        )
        .await;
    assert!(matches!(
        unknown_role,
        ToolOutcome::Error { ref code, .. } if code == "invalid_subagent_input"
    ));

    let outcome = tokio::time::timeout(
        Duration::from_secs(5),
        tool.execute(
            json!({
                "tasks": [{ "description": "explore", "prompt": "check", "agent_type": "explorer" }]
            }),
            &ctx,
        ),
    )
    .await
    .expect("read-only tool batch must run concurrently without deadlocking on barrier");

    assert!(!outcome.is_error());

    let reqs = provider.captured_requests();
    assert_eq!(reqs.len(), 3);
    let step1_tools: Vec<&str> = reqs[0].tools.iter().map(|t| t.name.as_str()).collect();
    let step2_tools: Vec<&str> = reqs[1].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(!step1_tools.contains(&"mcp_jira_search"));
    assert!(step2_tools.contains(&"mcp_jira_search"));
    assert!(!step2_tools.contains(&"mcp_jira_create_issue"));
}
