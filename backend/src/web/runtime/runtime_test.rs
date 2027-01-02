//! In-process standalone router and RuntimeHub tests for the native Rust runtime.
use super::config::StandaloneEnv;
use super::{router, RuntimeHub};
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use codeberg_d::session_store::StoreMode;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use tower::ServiceExt;

const PORT: u16 = 48099;
const HOST: &str = "127.0.0.1:48099";

fn build_test_hub(
    home: &Path,
    roots: &str,
    store_mode: StoreMode,
) -> (Arc<RuntimeHub>, axum::Router) {
    let (app, registry) =
        codeberg_d::startup_with_registry(home, roots, None).expect("startup registry");
    let app = codeberg_d::monitor(app, home).expect("monitor");

    let env = StandaloneEnv {
        web_root: None,
        store_mode,
        demo_mode: true,
        default_model: None,
        extensions_env: BTreeMap::new(),
        user_home: home.to_path_buf(),
    };

    let hub = RuntimeHub::new(home.to_path_buf(), PORT, registry, app, env, None, None);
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
async fn local_routes_return_ok_in_native_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");

    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn hello() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots, StoreMode::Json);

    let (status, _) = json_response(
        &app,
        json_req(
            "PUT",
            "/api/sessions/seed-1",
            json!({
                "title": "Native Check",
                "messages": [{
                    "id": "m1",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "hello native world" }]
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
        "/api/chat-search?q=native&scope=all",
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

    hub.shutdown().await;
}

#[tokio::test]
async fn rejects_cross_origin_invalid_host_and_unknown_project() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");

    fs::create_dir_all(&repo).unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots, StoreMode::Json);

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

#[tokio::test]
async fn native_chat_streams_and_finds_repo_needle() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");

    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("sample.rs"), "pub fn cold_native_needle() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, web) = build_test_hub(&home, &roots, StoreMode::Json);

    let resp = web
        .oneshot(json_req(
            "POST",
            "/api/chat",
            json!({
                "id": "native-chat",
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

    hub.shutdown().await;
}

#[test]
fn keyed_project_roots_reads_root_field_from_registry_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("my-repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let roots = format!("repo-key\t{}", repo.display());
    let (_, registry) = codeberg_d::startup_with_registry(&home, &roots, None).unwrap();
    let catalog = registry.browser_catalog().unwrap();
    let project_id = catalog["defaultId"].as_str().unwrap();

    let keyed = super::bridges::native_exec::tools::keyed_project_roots(&registry, project_id);
    assert_eq!(keyed.len(), 1);
    assert_eq!(keyed[0].0, "repo-key");
    assert_eq!(
        fs::canonicalize(&keyed[0].1).unwrap(),
        fs::canonicalize(&repo).unwrap()
    );
}

#[test]
fn convert_messages_handles_multimodal_blocks_without_ssrf_and_splits_step_start() {
    use codeberg_agent::hooks::HookMessage;
    use codeberg_llm::{ContentBlock, Role};

    let raw = vec![
        json!({
            "id": "u1",
            "role": "user",
            "parts": [
                { "type": "text", "text": "inspect attachments" },
                { "type": "file", "mediaType": "application/pdf", "url": "data:application/pdf;base64,JVBERg==" },
                { "type": "file", "mediaType": "text/plain", "url": "data:text/plain;base64,aGVsbG8=" },
                { "type": "file", "mediaType": "image/png", "url": "http://169.254.169.254/metadata" }
            ]
        }),
        json!({
            "id": "a1",
            "role": "assistant",
            "parts": [
                { "type": "step-start" },
                { "type": "text", "text": "step 1" },
                {
                    "type": "tool-grep",
                    "toolCallId": "tc1",
                    "input": { "pattern": "foo" },
                    "state": "output-available",
                    "output": { "matches": [] }
                },
                { "type": "step-start" },
                {
                    "type": "tool-read_file",
                    "toolCallId": "tc2",
                    "input": { "path": "a.rs" },
                    "state": "input-available"
                },
                {
                    "type": "tool-grep",
                    "toolCallId": "tc3",
                    "input": {},
                    "state": "input-streaming"
                },
                { "type": "step-start" },
                { "type": "text", "text": "final answer" }
            ]
        }),
    ];

    let rewritten = vec![HookMessage {
        role: "assistant".to_owned(),
        parts: Vec::new(),
    }];
    let converted =
        super::bridges::native_exec::messages_convert::convert_messages(&raw, &rewritten);

    assert_eq!(converted[0].role, Role::User);
    assert!(converted[0].content.iter().any(|block| matches!(
        block,
        ContentBlock::Image { media_type, data_base64: Some(_), url: None }
            if media_type == "application/pdf"
    )));
    assert!(converted[0]
        .content
        .iter()
        .any(|block| matches!(block, ContentBlock::Text { text } if text == "hello")));
    assert!(!converted[0]
        .content
        .iter()
        .any(|block| matches!(block, ContentBlock::Image { url: Some(_), .. })));

    // Assistant message splits cleanly across step-start boundaries and pairs incomplete tc2.
    assert_eq!(converted.len(), 6);
    assert_eq!(converted[1].role, Role::Assistant);
    assert_eq!(converted[2].role, Role::Tool);
    assert_eq!(converted[3].role, Role::Assistant);
    assert_eq!(converted[4].role, Role::Tool);
    assert_eq!(converted[5].role, Role::Assistant);

    assert!(converted[4].content.iter().any(|block| matches!(
        block,
        ContentBlock::ToolResult { call_id, is_error: true, .. } if call_id == "tc2"
    )));
    assert!(!converted[3]
        .content
        .iter()
        .any(|block| matches!(block, ContentBlock::ToolCall { id, .. } if id == "tc3")));
}

#[cfg(unix)]
#[tokio::test]
async fn usage_writer_refuses_symlinked_ledger_file() {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};

    let temp = tempfile::tempdir().unwrap();
    let usage_dir = temp.path().join("usage");
    let sentinel = temp.path().join("sentinel.txt");
    fs::create_dir_all(&usage_dir).unwrap();
    fs::write(&sentinel, "original").unwrap();

    let now = time::OffsetDateTime::now_utc();
    let ledger = usage_dir.join(format!(
        "{:04}-{:02}.jsonl",
        now.year(),
        u8::from(now.month())
    ));
    symlink(&sentinel, &ledger).unwrap();

    let failed = Arc::new(AtomicU64::new(0));
    let metric = json!({
        "timestamp": codeberg_d::schedules::now_unix_ms(),
        "kind": "chat",
        "key": "demo:agent",
        "model": "demo:agent",
        "inputTokens": 10,
        "outputTokens": 5
    });

    super::bridges::native_exec::usage::record_usage(&usage_dir, metric, &failed);
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "original");
    assert_eq!(failed.load(Ordering::Relaxed), 1);
}
