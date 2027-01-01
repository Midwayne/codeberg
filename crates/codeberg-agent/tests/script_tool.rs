use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::context::ContextStore;
use codeberg_agent::tools::mcp_bridge::{McpBridge, LOAD_MCP_TOOLS};
use codeberg_agent::tools::script::{ScriptConfig, ScriptTool};
use codeberg_agent::tools::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_mcp::{
    compute_fingerprint, McpCallResult, McpConfig, McpConnection, McpConnector, McpError, McpPool,
    McpServerConfig, McpToolDescriptor, McpTransportConfig,
};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

struct EchoTool {
    name: &'static str,
    read_only: bool,
}

#[async_trait]
impl ToolExecutor for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_string(),
            description: "Echo input value".to_string(),
            input_schema: json!({ "type": "object" }),
            read_only: self.read_only,
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        ToolOutcome::ok(json!({
            "tool": self.name,
            "call_id": ctx.tool_call_id,
            "value": args.get("value").cloned().unwrap_or(Value::Null),
        }))
    }
}

struct MockMcpConnection;

#[async_trait]
impl McpConnection for MockMcpConnection {
    async fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, McpError> {
        Ok(vec![
            McpToolDescriptor {
                server: "docs".to_string(),
                name: "lookup".to_string(),
                description: Some("Read docs".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(true),
            },
            McpToolDescriptor {
                server: "docs".to_string(),
                name: "write_note".to_string(),
                description: Some("Mutate docs".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(false),
            },
        ])
    }

    async fn call_tool(
        &self,
        tool: &str,
        args: Value,
        _cancel: CancellationToken,
    ) -> Result<McpCallResult, McpError> {
        Ok(McpCallResult {
            content: vec![json!({ "type": "text", "text": format!("mcp:{tool}") })],
            structured_content: Some(args),
            is_error: false,
        })
    }

    async fn close(&self) -> Result<(), McpError> {
        Ok(())
    }
}

struct MockMcpConnector;

#[async_trait]
impl McpConnector for MockMcpConnector {
    async fn connect(&self, _server: &McpServerConfig) -> Result<Arc<dyn McpConnection>, McpError> {
        Ok(Arc::new(MockMcpConnection))
    }
}

fn make_ctx(store: Option<Arc<ContextStore>>, cancel: CancellationToken) -> ToolCallContext {
    ToolCallContext {
        tool_call_id: "script-call".to_string(),
        project_id: Some("proj".to_string()),
        chat_id: Some("chat".to_string()),
        run_id: Some("run".to_string()),
        cancel,
        progress_tx: None,
        context_store: store,
    }
}

#[tokio::test]
async fn script_invokes_rust_tools_and_enforces_read_only_and_mcp_gating() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool {
        name: "echo",
        read_only: true,
    }));
    registry.register(Arc::new(EchoTool {
        name: "mutate",
        read_only: false,
    }));

    let server = McpServerConfig {
        name: "docs".to_string(),
        transport: McpTransportConfig::Stdio {
            command: "unused".to_string(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
        },
        disabled: false,
        timeout_ms: Some(5_000),
    };
    let fingerprint = compute_fingerprint(true, std::slice::from_ref(&server), &[]);
    let pool = Arc::new(McpPool::with_connector(Arc::new(MockMcpConnector)));
    pool.sync_project(
        "proj",
        &McpConfig {
            enabled: true,
            servers: vec![server],
            disabled_servers: Vec::new(),
            files: Vec::new(),
            sources: BTreeMap::new(),
            warnings: Vec::new(),
            fingerprint,
        },
    )
    .await;

    let bridge = Arc::new(McpBridge::new(pool, "proj"));
    bridge.register_into("proj", &mut registry).await;

    registry
        .execute(
            LOAD_MCP_TOOLS,
            json!({ "names": ["mcp_docs_lookup", "mcp_docs_write_note"] }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;

    let tool = ScriptTool::new(ScriptConfig::new("python3"), registry).with_mcp_provider(bridge);
    let code = r#"
import json
a, b = parallel([
    ("echo", {"value": 2}),
    ("mcp_docs_lookup", {"q": "intro"}),
])
blocked = []
for name in ("mutate", "mcp_docs_write_note"):
    try:
        call(name, value=1)
    except ToolError:
        blocked.append(name)
print(json.dumps({
    "names": list(TOOL_NAMES),
    "echo": a["value"],
    "mcp": b["content"][0]["text"],
    "blocked": blocked,
}))
"#;

    let outcome = tool
        .execute(
            json!({ "code": code }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };

    assert_eq!(output["exit_code"], 0);
    assert_eq!(output["tool_calls"], 2);

    let parsed: Value = serde_json::from_str(output["output"].as_str().unwrap().trim()).unwrap();
    assert_eq!(parsed["names"], json!(["echo", "mcp_docs_lookup"]));
    assert_eq!(parsed["echo"], 2);
    assert_eq!(parsed["mcp"], "mcp:lookup");
    assert_eq!(parsed["blocked"], json!(["mutate", "mcp_docs_write_note"]));
}

#[tokio::test]
async fn script_kills_on_timeout_and_cancellation() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool {
        name: "echo",
        read_only: true,
    }));

    let tool = ScriptTool::new(ScriptConfig::new("python3"), registry);

    let timed_out = tool
        .execute(
            json!({
                "code": "import time\ntime.sleep(30)",
                "timeout_seconds": 1
            }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = timed_out else {
        panic!("expected ok timed_out outcome, got {timed_out:?}");
    };
    assert_eq!(output["timed_out"], true);

    let cancel = CancellationToken::new();
    let cancel_task = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        cancel_task.cancel();
    });

    let started = tokio::time::Instant::now();
    let cancelled = tool
        .execute(
            json!({ "code": "import time\ntime.sleep(30)" }),
            &make_ctx(None, cancel),
        )
        .await;

    assert!(started.elapsed() < Duration::from_secs(5));
    match cancelled {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "script_cancelled"),
        other => panic!("expected script_cancelled, got {other:?}"),
    }
}

#[tokio::test]
async fn script_spills_large_stdout_and_supports_output_to_file() {
    let temp = TempDir::new().unwrap();
    let store = Arc::new(ContextStore::open(temp.path()).unwrap());

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool {
        name: "echo",
        read_only: true,
    }));

    let tool = ScriptTool::new(ScriptConfig::new("python3"), registry).with_spill_limit(500);

    let spilled = tool
        .execute(
            json!({ "code": "print('HEAD-' + ('x' * 5000) + '-TAIL')" }),
            &make_ctx(Some(Arc::clone(&store)), CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = spilled else {
        panic!("expected ok outcome, got {spilled:?}");
    };
    let text = output["output"].as_str().unwrap();
    assert!(text.starts_with("[spilled to "));
    assert!(text.contains("HEAD-"));
    assert!(text.contains("-TAIL"));

    let to_file = tool
        .execute(
            json!({
                "code": "print('alpha\\n' + ('y' * 2000) + '\\nomega')",
                "output_to_file": true
            }),
            &make_ctx(Some(store), CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = to_file else {
        panic!("expected ok outcome, got {to_file:?}");
    };
    let path = output["output_file"].as_str().unwrap();
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(saved.contains("alpha"));
    assert!(saved.contains("omega"));
    assert!(output["output_bytes"].as_u64().unwrap() > 2000);
    assert!(output["output_preview"].as_str().unwrap().contains("alpha"));
}

struct HangingReadTool {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    done_notify: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl ToolExecutor for HangingReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "slow_read".to_string(),
            description: "Blocks until cancelled".to_string(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        ctx.cancel.cancelled().await;
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.done_notify.notify_waiters();
        ToolOutcome::error("cancelled", "cancelled")
    }
}

#[tokio::test]
async fn script_excludes_batch_lookup_cancels_in_flight_rpcs_on_timeout_and_caps_lines() {
    let rpc_cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done_notify = Arc::new(tokio::sync::Notify::new());
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool {
        name: "batch_lookup",
        read_only: true,
    }));
    registry.register(Arc::new(HangingReadTool {
        cancelled: Arc::clone(&rpc_cancelled),
        done_notify: Arc::clone(&done_notify),
    }));

    let tool = ScriptTool::new(ScriptConfig::new("python3"), registry);

    let check_names = tool
        .execute(
            json!({ "code": "import json; print(json.dumps(list(TOOL_NAMES)))" }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok { output, .. } = check_names else {
        panic!("expected ok, got {check_names:?}");
    };
    let names: Value = serde_json::from_str(output["output"].as_str().unwrap().trim()).unwrap();
    assert_eq!(names, json!(["slow_read"]));

    let notified = done_notify.notified();
    let timed_out = tool
        .execute(
            json!({
                "code": "call('slow_read')",
                "timeout_seconds": 2
            }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok { output, .. } = timed_out else {
        panic!("expected timed out ok, got {timed_out:?}");
    };
    assert_eq!(output["timed_out"], true, "output={output}");
    assert_eq!(output["tool_calls"], 1, "output={output}");

    if !rpc_cancelled.load(std::sync::atomic::Ordering::SeqCst) {
        let _ = tokio::time::timeout(Duration::from_secs(2), notified).await;
    }
    assert!(
        rpc_cancelled.load(std::sync::atomic::Ordering::SeqCst),
        "expected RPC cancelled; output={output}"
    );

    let big_line = tool
        .execute(
            json!({
                "code": "import os\nos.write(1, b'a' * (5 * 1024 * 1024) + b'\\nAFTER_BIG\\n')"
            }),
            &make_ctx(None, CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok { output, .. } = big_line else {
        panic!("expected ok big_line, got {big_line:?}");
    };
    assert_eq!(output["exit_code"], 0);
    assert!(output["output"].as_str().unwrap().contains("AFTER_BIG"));
}
