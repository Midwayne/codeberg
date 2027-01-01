use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::tools::browser::{
    browser_tools, BrowserConfig, BrowserSupervisor, BrowserTaskOptions, BrowserUsage,
    BrowserUsageSink,
};
use codeberg_agent::tools::{ToolCallContext, ToolOutcome, ToolRegistry};
use serde_json::json;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

const MOCK_BROWSER_WORKER_PY: &str = r#"
import json, os, signal, sys, time

state = {"count": 0}
closing = False

def on_term(_signum, _frame):
    global closing
    closing = True
    sys.exit(130)

signal.signal(signal.SIGTERM, on_term)

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    req = json.loads(line)
    if req.get("close"):
        break
    task = req.get("task", "")
    if task.startswith("slow:"):
        time.sleep(30)
        continue
    state["count"] += 1
    out = {
        "status": "completed",
        "result": f"step={state['count']}:pid={os.getpid()}:vision={req.get('vision')}:task={task}",
        "urls": ["https://example.com"],
        "keepOpen": bool(req.get("keepOpen")),
        "usage": {
            "inputTokens": 12,
            "outputTokens": 5,
            "cacheReadTokens": 0,
            "cacheWriteTokens": 0,
        },
    }
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
    if not req.get("keepOpen"):
        break
"#;

struct RecordingUsage {
    items: Mutex<Vec<(String, BrowserUsage)>>,
}

#[async_trait]
impl BrowserUsageSink for RecordingUsage {
    async fn record(&self, model: &str, usage: BrowserUsage) {
        self.items.lock().unwrap().push((model.to_string(), usage));
    }
}

fn mock_config(has_vision: bool, usage: Option<Arc<dyn BrowserUsageSink>>) -> BrowserConfig {
    let mut cfg = BrowserConfig::new("openai", "gpt-5")
        .with_enabled(true)
        .with_vision(true)
        .with_has_vision(has_vision)
        .with_worker_command(["python3", "-u", "-c", MOCK_BROWSER_WORKER_PY]);

    if let Some(sink) = usage {
        cfg = cfg.with_usage_sink(sink);
    }

    cfg
}

fn scoped_ctx(project: &str, chat: &str, cancel: CancellationToken) -> ToolCallContext {
    let mut ctx = ToolCallContext::minimal("browser-call", cancel);
    ctx.project_id = Some(project.to_string());
    ctx.chat_id = Some(chat.to_string());

    ctx
}

#[tokio::test]
async fn vision_gating_rejects_new_session_when_has_vision_is_false() {
    let supervisor = Arc::new(BrowserSupervisor::new(mock_config(false, None)));

    let err = supervisor
        .run_task(
            "proj-1",
            "chat-1",
            "Open example.com",
            BrowserTaskOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code(), "browser_vision_required");
}

#[tokio::test]
async fn retains_sessions_per_project_and_chat_records_usage_and_closes_explicitly() {
    let usage = Arc::new(RecordingUsage {
        items: Mutex::new(Vec::new()),
    });
    let supervisor = Arc::new(BrowserSupervisor::new(mock_config(
        true,
        Some(Arc::clone(&usage) as Arc<dyn BrowserUsageSink>),
    )));

    let mut registry = ToolRegistry::new();
    for tool in browser_tools(Arc::clone(&supervisor)) {
        registry.register(tool);
    }

    let first = registry
        .execute(
            "browser_task",
            json!({ "task": "open page", "keep_open": true }),
            &scoped_ctx("proj-1", "chat-a", CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok {
        output: first_out, ..
    } = first
    else {
        panic!("expected ok first output, got {first:?}");
    };
    let session_id = first_out["session_id"].as_str().unwrap().to_string();
    assert_eq!(first_out["kept_open"], true);
    assert!(first_out["result"].as_str().unwrap().contains("step=1:"));

    // Another chat in the same project must not see or use chat-a's retained session.
    let other_sessions = registry
        .execute(
            "browser_sessions",
            json!({}),
            &scoped_ctx("proj-1", "chat-b", CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok {
        output: other_out, ..
    } = other_sessions
    else {
        panic!("expected ok sessions output");
    };
    assert_eq!(other_out["sessions"], json!([]));

    let stolen = registry
        .execute(
            "browser_task",
            json!({ "task": "hijack", "session_id": session_id }),
            &scoped_ctx("proj-1", "chat-b", CancellationToken::new()),
        )
        .await;
    match stolen {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "browser_session_unavailable"),
        other => panic!("expected unavailable error, got {other:?}"),
    }

    // Follow-up in owning chat reuses the same Python worker process (step=2).
    let second = registry
        .execute(
            "browser_task",
            json!({ "task": "click next", "session_id": session_id }),
            &scoped_ctx("proj-1", "chat-a", CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok {
        output: second_out, ..
    } = second
    else {
        panic!("expected ok second output, got {second:?}");
    };
    assert_eq!(second_out["kept_open"], true);
    assert!(second_out["result"].as_str().unwrap().contains("step=2:"));

    assert_eq!(usage.items.lock().unwrap().len(), 2);

    let closed = registry
        .execute(
            "browser_close",
            json!({ "session_id": session_id }),
            &scoped_ctx("proj-1", "chat-a", CancellationToken::new()),
        )
        .await;
    let ToolOutcome::Ok {
        output: closed_out, ..
    } = closed
    else {
        panic!("expected ok close output, got {closed:?}");
    };
    assert_eq!(closed_out["status"], "closed");
    assert!(supervisor
        .list_sessions("proj-1", "chat-a")
        .await
        .is_empty());
}

#[tokio::test]
async fn scoped_teardown_by_chat_project_global_disable_and_cancellation() {
    let settings_dir = TempDir::new().unwrap();
    let settings_path = settings_dir.path().join("tools.json");
    std::fs::write(
        &settings_path,
        json!({ "webSearch": true, "browserUse": true, "browserVision": true }).to_string(),
    )
    .unwrap();

    let cfg = mock_config(true, None).with_settings_path(&settings_path);
    let supervisor = Arc::new(BrowserSupervisor::new(cfg));

    let keep = BrowserTaskOptions {
        session_id: None,
        keep_open: Some(true),
    };

    let s_p1_a = supervisor
        .run_task(
            "proj-1",
            "chat-a",
            "t1",
            keep.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap()
        .session_id
        .unwrap();
    let _s_p1_b = supervisor
        .run_task(
            "proj-1",
            "chat-b",
            "t2",
            keep.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap()
        .session_id
        .unwrap();
    let _s_p2_a = supervisor
        .run_task(
            "proj-2",
            "chat-a",
            "t3",
            keep.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap()
        .session_id
        .unwrap();

    // Chat teardown removes only (proj-1, chat-a).
    supervisor.close_chat("proj-1", "chat-a").await;
    assert!(supervisor
        .list_sessions("proj-1", "chat-a")
        .await
        .is_empty());
    assert_eq!(supervisor.list_sessions("proj-1", "chat-b").await.len(), 1);
    assert_eq!(supervisor.list_sessions("proj-2", "chat-a").await.len(), 1);
    assert!(supervisor
        .close_session("proj-1", "chat-a", &s_p1_a)
        .await
        .is_err());

    // Project teardown removes proj-1 without touching proj-2.
    supervisor.close_project("proj-1").await;
    assert!(supervisor
        .list_sessions("proj-1", "chat-b")
        .await
        .is_empty());
    assert_eq!(supervisor.list_sessions("proj-2", "chat-a").await.len(), 1);

    // Global disable tears down remaining sessions and blocks new runs.
    supervisor.disable_web().await;
    assert!(supervisor
        .list_sessions("proj-2", "chat-a")
        .await
        .is_empty());
    let disabled_err = supervisor
        .run_task(
            "proj-2",
            "chat-a",
            "after disable",
            BrowserTaskOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(disabled_err.code(), "browser_disabled");

    // Cancellation terminates an in-flight worker immediately.
    let cancel_sup = Arc::new(BrowserSupervisor::new(mock_config(true, None)));
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        trigger.cancel();
    });

    let started = tokio::time::Instant::now();
    let err = cancel_sup
        .run_task(
            "proj-c",
            "chat-c",
            "slow:wait",
            BrowserTaskOptions::default(),
            cancel,
        )
        .await
        .unwrap_err();

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(err.code(), "browser_cancelled");
}
