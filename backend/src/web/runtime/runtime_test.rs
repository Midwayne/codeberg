//! In-process standalone router and RuntimeHub tests proving Cold supervisor invariants.
#[path = "../../../tests/common/mod.rs"]
mod test_common;

use super::config::{ExecutionEngine, ProviderPresence, StandaloneEnv};
use super::{router, RuntimeHub};
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use codeberg_d::execution::ExecutionConfig;
use codeberg_d::session_store::StoreMode;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const PORT: u16 = 48099;
const HOST: &str = "127.0.0.1:48099";

fn find_node() -> PathBuf {
    let out = Command::new("which")
        .arg("node")
        .output()
        .expect("which node");
    assert!(out.status.success(), "node must be installed");
    PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
}

fn build_test_hub(
    home: &Path,
    roots: &str,
    store_mode: StoreMode,
    idle_timeout: Duration,
    demo_delay_ms: u64,
) -> (Arc<RuntimeHub>, axum::Router) {
    let (app, registry) =
        codeberg_d::startup_with_registry(home, roots, None).expect("startup registry");
    let app = codeberg_d::monitor(app, home).expect("monitor");

    let mut exec = ExecutionConfig::new(
        find_node(),
        test_common::resolve_execution_bundle(),
        home.to_path_buf(),
    );
    exec.daemon_url = Some("http://127.0.0.1:1".to_owned());
    exec.idle_timeout = idle_timeout;
    exec.startup_timeout = Duration::from_secs(10);
    exec.shutdown_timeout = Duration::from_secs(5);
    exec.demo_mode = true;
    exec.extra_env.push((
        "CODEBERG_DEMO_DELAY_MS".to_owned(),
        demo_delay_ms.to_string(),
    ));

    let env = StandaloneEnv {
        web_root: None,
        store_mode,
        demo_mode: true,
        execution_engine: ExecutionEngine::Node,
        default_model: None,
        providers: ProviderPresence {
            demo: true,
            ..Default::default()
        },
        extensions_env: BTreeMap::new(),
        user_home: home.to_path_buf(),
        execution_configured: true,
    };

    let hub = RuntimeHub::new(
        home.to_path_buf(),
        "http://127.0.0.1:1".to_owned(),
        registry,
        app,
        env,
        exec,
        None,
        None,
    );
    let web = router(Arc::clone(&hub), PORT);

    (hub, web)
}

async fn json_response(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(req).await.expect("oneshot");
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    (status, value)
}

fn get_req(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap()
}

fn json_req(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, format!("http://{HOST}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

#[tokio::test]
async fn local_routes_leave_execution_supervisor_completely_cold() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn hello() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots, StoreMode::Json, Duration::from_secs(60), 0);

    let (status, _) = json_response(
        &app,
        json_req(
            "PUT",
            "/api/sessions/seed-1",
            json!({
                "title": "Cold Check",
                "messages": [{
                    "id": "m1",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "hello cold world" }]
                }]
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    for path in [
        "/api/projects",
        "/api/project/status",
        "/api/sessions",
        "/api/sessions/seed-1",
        "/api/sessions/seed-1?offset=0&limit=5",
        "/api/chat-search?q=cold&scope=all",
        "/api/extensions",
        "/api/settings/themes",
        "/api/settings/usage",
        "/api/settings/resources",
        "/api/settings/canvas",
        "/api/settings/tools",
        "/api/meta",
        "/api/setup",
        "/api/commands",
        "/api/models",
        "/api/learning",
        "/api/learning/settings",
        "/api/learning/status",
        "/api/learning/review",
        "/api/learning/evaluations",
        "/api/learning/dreaming",
        "/api/learning/codebase",
        "/api/learning/knowledge",
        "/api/schedules",
        "/api/update",
    ] {
        let (code, _) = json_response(&app, get_req(path)).await;
        assert_eq!(code, StatusCode::OK, "expected 200 for {path}");
    }

    let snap = hub.supervisor.snapshot();
    assert_eq!(
        snap.worker_pid, None,
        "no Node worker may spawn for local routes"
    );
    assert_eq!(snap.active_turns, 0);
    assert_eq!(snap.reclaimed_count, 0);

    hub.shutdown().await;
}

#[tokio::test]
async fn chat_lazily_spawns_reclaims_idle_and_respawns_fresh_pid() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(
        &home,
        &roots,
        StoreMode::Sqlite,
        Duration::from_millis(600),
        0,
    );

    assert_eq!(hub.supervisor.snapshot().worker_pid, None);

    let first = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/chat",
            json!({
                "id": "chat-lazy",
                "requestId": "req-1",
                "messages": [{
                    "id": "u1",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "find chunk" }]
                }]
            }),
        ))
        .await
        .unwrap();

    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(first.headers()["content-type"], "text/event-stream");
    assert_eq!(first.headers()["cache-control"], "no-cache");
    assert_eq!(first.headers()["x-vercel-ai-ui-message-stream"], "v1");
    assert_eq!(first.headers()["x-accel-buffering"], "no");
    assert!(first.headers().contains_key("x-codeberg-run"));
    assert!(first.headers().contains_key("x-codeberg-status"));

    let body = timeout(
        Duration::from_secs(15),
        to_bytes(first.into_body(), 1024 * 1024),
    )
    .await
    .unwrap()
    .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(text.contains("data: [DONE]\n\n"));

    let pid_1 = hub
        .supervisor
        .snapshot()
        .worker_pid
        .expect("worker must be alive right after chat");

    // Wait for idle reclamation to reap pid_1.
    let reclaimed = timeout(Duration::from_secs(8), async {
        loop {
            let snap = hub.supervisor.snapshot();
            if snap.worker_pid.is_none() && snap.reclaimed_count >= 1 {
                return snap;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("idle worker should be reclaimed");
    assert_eq!(reclaimed.worker_pid, None);
    assert!(reclaimed.reclaimed_count >= 1);

    // Verify SQLite persistence survived.
    let (status, saved) = json_response(&app, get_req("/api/sessions/chat-lazy")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(saved["messages"].as_array().unwrap().len() >= 2);

    // Second chat must transparently spawn a fresh worker PID.
    let second = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/chat",
            json!({
                "id": "chat-lazy-2",
                "requestId": "req-2",
                "messages": [{
                    "id": "u2",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "second turn" }]
                }]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let _ = timeout(
        Duration::from_secs(15),
        to_bytes(second.into_body(), 1024 * 1024),
    )
    .await
    .unwrap()
    .unwrap();

    let pid_2 = hub
        .supervisor
        .snapshot()
        .worker_pid
        .expect("fresh worker must start on demand");
    assert_ne!(pid_1, pid_2);

    hub.shutdown().await;
}

#[tokio::test]
async fn rejects_cross_origin_invalid_host_and_unknown_project() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots, StoreMode::Json, Duration::from_secs(60), 0);

    let bad_host = Request::builder()
        .uri("/api/projects")
        .header(header::HOST, "evil.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(bad_host).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    let cross_origin = Request::builder()
        .method("POST")
        .uri("/api/chat")
        .header(header::HOST, HOST)
        .header(header::ORIGIN, "https://attacker.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(cross_origin).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let unknown_project = Request::builder()
        .method("GET")
        .uri("/api/sessions")
        .header(header::HOST, HOST)
        .header("x-codeberg-project", "does-not-exist")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(unknown_project).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );

    let duplicate_header = Request::builder()
        .method("GET")
        .uri("/api/sessions")
        .header(header::HOST, HOST)
        .header("x-codeberg-project", "one")
        .header("x-codeberg-project", "two")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone()
            .oneshot(duplicate_header)
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    hub.shutdown().await;
}

#[test]
fn execution_engine_defaults_to_native_and_parses_node_rollback() {
    assert_eq!(ExecutionEngine::parse(None), ExecutionEngine::Native);
    assert_eq!(ExecutionEngine::parse(Some("")), ExecutionEngine::Native);
    assert_eq!(
        ExecutionEngine::parse(Some("native")),
        ExecutionEngine::Native
    );
    assert_eq!(
        ExecutionEngine::parse(Some("unknown")),
        ExecutionEngine::Native
    );
    assert_eq!(ExecutionEngine::parse(Some("node")), ExecutionEngine::Node);
    assert_eq!(
        ExecutionEngine::parse(Some(" NODE ")),
        ExecutionEngine::Node
    );
}

#[tokio::test]
async fn native_chat_leaves_supervisor_completely_cold() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("sample.rs"), "pub fn cold_native_needle() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (app, registry) =
        codeberg_d::startup_with_registry(&home, &roots, None).expect("startup registry");
    let app = codeberg_d::monitor(app, &home).expect("monitor");

    let exec = ExecutionConfig::new(
        PathBuf::from("/nonexistent/node"),
        PathBuf::from("/nonexistent/bundle.js"),
        home.clone(),
    );
    let env = StandaloneEnv {
        web_root: None,
        store_mode: StoreMode::Json,
        demo_mode: true,
        execution_engine: ExecutionEngine::Native,
        default_model: None,
        providers: ProviderPresence {
            demo: true,
            ..Default::default()
        },
        extensions_env: BTreeMap::new(),
        user_home: home.clone(),
        execution_configured: false,
    };

    let hub = RuntimeHub::new(
        home,
        "http://127.0.0.1:1".to_owned(),
        registry,
        app,
        env,
        exec,
        None,
        None,
    );
    let web = router(Arc::clone(&hub), PORT);

    let resp = web
        .oneshot(json_req(
            "POST",
            "/api/chat",
            json!({
                "id": "native-cold",
                "requestId": "req-1",
                "messages": [{
                    "id": "u1",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "find cold_native_needle" }]
                }]
            }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = timeout(
        Duration::from_secs(15),
        to_bytes(resp.into_body(), 1024 * 1024),
    )
    .await
    .unwrap()
    .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(text.contains("data: [DONE]\n\n"));
    assert!(text.contains("cold_native_needle"));

    let snap = hub.supervisor.snapshot();
    assert_eq!(snap.worker_pid, None);
    assert_eq!(snap.active_turns, 0);
    assert_eq!(snap.reclaimed_count, 0);

    hub.shutdown().await;
}
