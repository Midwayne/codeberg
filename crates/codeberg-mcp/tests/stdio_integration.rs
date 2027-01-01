use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use codeberg_mcp::{
    compute_fingerprint, McpConfig, McpConnection, McpConnector, McpError, McpPool,
    McpServerConfig, McpServerStatus, McpTransportConfig, RmcpClient,
};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

const MOCK_STDIO_PY: &str = r#"
import json, os, sys, threading, time

method_log = os.environ.get("METHOD_LOG")
pid_log = os.environ.get("PID_LOG")
startup_delay_ms = int(os.environ.get("STARTUP_DELAY_MS", "0"))
hang_init = os.environ.get("HANG_INIT") == "1"

if pid_log:
    with open(pid_log, "a", encoding="utf-8") as f:
        f.write(f"{os.getpid()}\n")

write_lock = threading.Lock()
cancelled = set()
cancel_event = threading.Event()

def log_method(name):
    if method_log:
        with open(method_log, "a", encoding="utf-8") as f:
            f.write(f"{name}\n")

def send(obj):
    line = json.dumps({"jsonrpc": "2.0", **obj}) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def handle_call(req_id, params):
    name = params.get("name")
    args = params.get("arguments") or {}
    if name == "echo":
        send({
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": str(args.get("msg", ""))}],
                "structuredContent": {"echo": args, "pid": os.getpid()},
                "isError": False,
            },
        })
    elif name == "env_check":
        send({
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": "env"}],
                "structuredContent": {
                    "ambient_present": "CODEBERG_TEST_AMBIENT_SECRET" in os.environ,
                    "explicit": os.environ.get("EXPLICIT_VAR"),
                    "pid": os.getpid(),
                },
            },
        })
    elif name == "fail":
        send({
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": "boom"}],
                "isError": True,
            },
        })
    elif name == "slow":
        delay_ms = int(args.get("delay_ms", 2000))
        deadline = time.monotonic() + (delay_ms / 1000.0)
        while time.monotonic() < deadline:
            if req_id in cancelled:
                return
            time.sleep(0.02)
        send({
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": "finished"}],
            },
        })
    else:
        send({"id": req_id, "error": {"code": -32601, "message": f"unknown tool {name}"}})

if startup_delay_ms > 0:
    time.sleep(startup_delay_ms / 1000.0)

for raw_line in sys.stdin:
    raw_line = raw_line.strip()
    if not raw_line:
        continue
    msg = json.loads(raw_line)
    method = msg.get("method", "")
    log_method(method)
    req_id = msg.get("id")

    if method == "server/discover":
        send({"id": req_id, "error": {"code": -32601, "message": "should not probe"}})
    elif method == "initialize":
        if hang_init:
            time.sleep(30)
            continue
        version = (msg.get("params") or {}).get("protocolVersion", "2025-03-26")
        send({
            "id": req_id,
            "result": {
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "mock-py", "version": "1.0.0"},
            },
        })
    elif method == "notifications/initialized":
        pass
    elif method == "notifications/cancelled":
        target = (msg.get("params") or {}).get("requestId")
        cancelled.add(target)
        cancel_event.set()
    elif method == "tools/list":
        send({
            "id": req_id,
            "result": {
                "tools": [
                    {"name": "echo", "description": "Echo msg", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": True}},
                    {"name": "env_check", "description": "Inspect env", "inputSchema": {"type": "object"}},
                    {"name": "fail", "description": "Return isError", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": False}},
                    {"name": "slow", "description": "Sleep", "inputSchema": {"type": "object"}},
                ]
            },
        })
    elif method == "tools/call":
        t = threading.Thread(target=handle_call, args=(req_id, msg.get("params") or {}), daemon=True)
        t.start()
"#;

fn stdio_server_config(
    name: &str,
    method_log: &Path,
    pid_log: &Path,
    extra_env: Vec<(&str, &str)>,
    timeout_ms: Option<u64>,
) -> McpServerConfig {
    let mut env = BTreeMap::new();
    env.insert("METHOD_LOG".to_string(), method_log.display().to_string());
    env.insert("PID_LOG".to_string(), pid_log.display().to_string());

    for (key, value) in extra_env {
        env.insert(key.to_string(), value.to_string());
    }

    McpServerConfig {
        name: name.to_string(),
        transport: McpTransportConfig::Stdio {
            command: "python3".to_string(),
            args: vec![
                "-u".to_string(),
                "-c".to_string(),
                MOCK_STDIO_PY.to_string(),
            ],
            env,
            cwd: None,
        },
        disabled: false,
        timeout_ms,
    }
}

fn config_with_servers(servers: Vec<McpServerConfig>) -> McpConfig {
    let fingerprint = compute_fingerprint(true, &servers, &[]);

    McpConfig {
        enabled: true,
        servers,
        disabled_servers: Vec::new(),
        files: Vec::new(),
        sources: BTreeMap::new(),
        warnings: Vec::new(),
        fingerprint,
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(ToOwned::to_owned)
        .collect()
}

fn pid_exists(pid: i32) -> bool {
    let proc_path = Path::new("/proc").join(pid.to_string());

    if !proc_path.exists() {
        return false;
    }

    let status = fs::read_to_string(proc_path.join("status")).unwrap_or_default();
    !status.contains("State:\tZ")
}

async fn wait_pid_gone(pid: i32, limit: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + limit;

    while tokio::time::Instant::now() < deadline {
        if !pid_exists(pid) {
            return true;
        }

        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    !pid_exists(pid)
}

#[tokio::test]
async fn stdio_handshake_env_isolation_calls_and_errors() {
    let dir = TempDir::new().unwrap();
    let method_log = dir.path().join("methods.log");
    let pid_log = dir.path().join("pids.log");

    // Set an ambient secret so we prove CommandWrap env_clear isolates stdio children.
    std::env::set_var("CODEBERG_TEST_AMBIENT_SECRET", "top-secret");

    let server = stdio_server_config(
        "mock",
        &method_log,
        &pid_log,
        vec![("STARTUP_DELAY_MS", "350"), ("EXPLICIT_VAR", "hello")],
        Some(10_000),
    );
    let client = RmcpClient::connect(&server).await.unwrap();

    let tools = client.list_tools().await.unwrap();
    let tool_names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tool_names, vec!["echo", "env_check", "fail", "slow"]);

    let hints: Vec<Option<bool>> = tools.iter().map(|t| t.read_only_hint).collect();
    assert_eq!(hints, vec![Some(true), None, Some(false), None]);
    assert!(tools[0].is_read_only());
    assert!(!tools[1].is_read_only());
    assert!(!tools[2].is_read_only());

    let echo = client
        .call_tool("echo", json!({ "msg": "hi" }), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(echo.text_content(), "hi");
    assert!(!echo.is_error);
    assert_eq!(echo.structured_content.unwrap()["echo"]["msg"], "hi");

    let env_res = client
        .call_tool("env_check", json!({}), CancellationToken::new())
        .await
        .unwrap();
    let env_json = env_res.structured_content.unwrap();
    assert_eq!(env_json["ambient_present"], false);
    assert_eq!(env_json["explicit"], "hello");

    let fail_res = client
        .call_tool("fail", json!({}), CancellationToken::new())
        .await
        .unwrap();
    assert!(fail_res.is_error);
    assert_eq!(fail_res.text_content(), "boom");

    let bad_args = client
        .call_tool("echo", json!(["not-an-object"]), CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(bad_args.code(), "invalid_mcp_configuration");

    client.close().await.unwrap();

    let methods = read_lines(&method_log);
    assert!(!methods.iter().any(|m| m == "server/discover"));
    assert_eq!(
        methods
            .iter()
            .filter(|m| m.as_str() == "initialize")
            .count(),
        1
    );
}

#[tokio::test]
async fn stdio_timeout_and_cancellation_notify_server() {
    let dir = TempDir::new().unwrap();
    let method_log = dir.path().join("methods.log");
    let pid_log = dir.path().join("pids.log");

    let server = stdio_server_config("mock", &method_log, &pid_log, vec![], Some(1_500));
    let client = RmcpClient::connect(&server).await.unwrap();

    let timed_out = client
        .call_tool(
            "slow",
            json!({ "delay_ms": 8000 }),
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(timed_out.code(), "mcp_timeout");

    client.close().await.unwrap();

    let cancel_dir = TempDir::new().unwrap();
    let cancel_log = cancel_dir.path().join("methods.log");
    let cancel_pids = cancel_dir.path().join("pids.log");
    let long_server = stdio_server_config("mock", &cancel_log, &cancel_pids, vec![], Some(5_000));
    let long_client = RmcpClient::connect(&long_server).await.unwrap();

    let token = CancellationToken::new();
    let trigger = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        trigger.cancel();
    });

    let cancelled = long_client
        .call_tool("slow", json!({ "delay_ms": 3000 }), token)
        .await
        .unwrap_err();
    assert_eq!(cancelled.code(), "mcp_cancelled");

    let cancel_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !read_lines(&cancel_log)
        .iter()
        .any(|m| m == "notifications/cancelled")
    {
        assert!(
            tokio::time::Instant::now() < cancel_deadline,
            "server did not record notifications/cancelled"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    long_client.close().await.unwrap();
}

#[tokio::test]
async fn stdio_init_timeout_cleans_up_child_process() {
    let dir = TempDir::new().unwrap();
    let method_log = dir.path().join("methods.log");
    let pid_log = dir.path().join("pids.log");
    let server = stdio_server_config(
        "hung",
        &method_log,
        &pid_log,
        vec![("HANG_INIT", "1")],
        Some(1_500),
    );

    let err = match RmcpClient::connect(&server).await {
        Ok(_) => panic!("hung initialize should time out"),
        Err(err) => err,
    };
    assert_eq!(err.code(), "mcp_timeout");

    let methods = read_lines(&method_log);
    assert!(methods.iter().any(|m| m == "initialize"));
    let pids: Vec<i32> = read_lines(&pid_log)
        .into_iter()
        .filter_map(|line| line.parse().ok())
        .collect();
    assert_eq!(pids.len(), 1);
    assert!(wait_pid_gone(pids[0], Duration::from_secs(2)).await);
}

struct FailingConnector;

#[async_trait]
impl McpConnector for FailingConnector {
    async fn connect(&self, server: &McpServerConfig) -> Result<Arc<dyn McpConnection>, McpError> {
        if server.name == "broken" {
            return Err(McpError::Transport("boom".to_string()));
        }

        let client = RmcpClient::connect(server).await?;

        Ok(Arc::new(client))
    }
}

#[tokio::test]
async fn pool_reuses_same_fingerprint_hot_reloads_and_isolates_failures() {
    let dir = TempDir::new().unwrap();
    let method_log = dir.path().join("methods.log");
    let pid_log = dir.path().join("pids.log");

    let broken = McpServerConfig {
        name: "broken".to_string(),
        transport: McpTransportConfig::Sse {
            url: "https://example.com/sse".to_string(),
            headers: BTreeMap::new(),
        },
        disabled: false,
        timeout_ms: None,
    };
    let srv_v1 = stdio_server_config(
        "mock",
        &method_log,
        &pid_log,
        vec![("EXPLICIT_VAR", "v1")],
        Some(5_000),
    );
    let cfg_v1 = config_with_servers(vec![srv_v1, broken.clone()]);
    let pool = McpPool::with_connector(Arc::new(FailingConnector));

    let reports = pool.sync_project("proj-a", &cfg_v1).await;
    assert_eq!(reports.len(), 2);
    assert!(matches!(
        reports.iter().find(|r| r.name == "mock").unwrap().status,
        McpServerStatus::Connected { tool_count: 4 }
    ));
    assert!(matches!(
        reports.iter().find(|r| r.name == "broken").unwrap().status,
        McpServerStatus::Unavailable { .. }
    ));

    let first_call = pool
        .call_tool(
            "proj-a",
            "mcp_mock_env_check",
            json!({}),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let pid_v1 = first_call.structured_content.unwrap()["pid"]
        .as_i64()
        .unwrap() as i32;

    // Identical fingerprint must reuse the exact running child PID.
    pool.sync_project("proj-a", &cfg_v1).await;
    let second_call = pool
        .call_tool(
            "proj-a",
            "mcp_mock_env_check",
            json!({}),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        second_call.structured_content.unwrap()["pid"]
            .as_i64()
            .unwrap() as i32,
        pid_v1
    );

    // Changing env changes fingerprint, triggering teardown of v1 and spawn of v2.
    let srv_v2 = stdio_server_config(
        "mock",
        &method_log,
        &pid_log,
        vec![("EXPLICIT_VAR", "v2")],
        Some(5_000),
    );
    let cfg_v2 = config_with_servers(vec![srv_v2, broken]);
    assert_ne!(cfg_v1.fingerprint, cfg_v2.fingerprint);

    pool.sync_project("proj-a", &cfg_v2).await;
    let v2_res = pool
        .call_tool(
            "proj-a",
            "mcp_mock_env_check",
            json!({}),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let v2_json: Value = v2_res.structured_content.unwrap();
    let pid_v2 = v2_json["pid"].as_i64().unwrap() as i32;
    assert_eq!(v2_json["explicit"], "v2");
    assert_ne!(pid_v2, pid_v1);
    assert!(wait_pid_gone(pid_v1, Duration::from_secs(2)).await);

    pool.shutdown_all().await;
    assert!(pool.list_all_tools("proj-a").await.is_empty());
    assert!(wait_pid_gone(pid_v2, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn pool_shutdown_all_during_in_flight_sync_closes_raced_connections() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::Notify;

    struct TrackedConnection {
        closed: Arc<AtomicBool>,
    }

    #[async_trait]
    impl McpConnection for TrackedConnection {
        async fn list_tools(&self) -> Result<Vec<codeberg_mcp::McpToolDescriptor>, McpError> {
            Ok(vec![codeberg_mcp::McpToolDescriptor {
                server: "slow".to_string(),
                name: "ping".to_string(),
                description: None,
                input_schema: json!({}),
                read_only_hint: None,
            }])
        }

        async fn call_tool(
            &self,
            _tool: &str,
            _args: Value,
            _cancel: CancellationToken,
        ) -> Result<codeberg_mcp::McpCallResult, McpError> {
            unreachable!()
        }

        async fn close(&self) -> Result<(), McpError> {
            self.closed.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    struct GatedConnector {
        entered: Arc<Notify>,
        release: Arc<Notify>,
        closed: Arc<AtomicBool>,
    }

    #[async_trait]
    impl McpConnector for GatedConnector {
        async fn connect(
            &self,
            _server: &McpServerConfig,
        ) -> Result<Arc<dyn McpConnection>, McpError> {
            self.entered.notify_one();
            self.release.notified().await;
            Ok(Arc::new(TrackedConnection {
                closed: Arc::clone(&self.closed),
            }))
        }
    }

    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let closed = Arc::new(AtomicBool::new(false));
    let pool = Arc::new(McpPool::with_connector(Arc::new(GatedConnector {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
        closed: Arc::clone(&closed),
    })));

    let cfg = config_with_servers(vec![McpServerConfig {
        name: "slow".to_string(),
        transport: McpTransportConfig::Stdio {
            command: "echo".to_string(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
        },
        disabled: false,
        timeout_ms: None,
    }]);

    let pool_sync = Arc::clone(&pool);
    let sync_task = tokio::spawn(async move { pool_sync.sync_project("proj-race", &cfg).await });

    entered.notified().await;
    pool.shutdown_all().await;
    release.notify_one();

    let reports = sync_task.await.unwrap();
    assert!(reports.is_empty());
    assert!(
        closed.load(Ordering::SeqCst),
        "raced connection must be closed immediately"
    );
    assert!(pool.list_all_tools("proj-race").await.is_empty());
    assert!(pool.reports("proj-race").await.is_empty());
}
