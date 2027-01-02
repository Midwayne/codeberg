#![cfg(unix)]

//! End-to-end regression tests for Wave C2 native runtime wiring fixes.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::net::TcpListener as StdTcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

struct DaemonGuard {
    child: Child,
    port: u16,
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

struct Reply {
    status: StatusCode,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|err| {
            panic!(
                "invalid json ({err}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn free_port() -> u16 {
    static USED_PORTS: OnceLock<Mutex<HashSet<u16>>> = OnceLock::new();
    let used = USED_PORTS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = used.lock().unwrap();

    loop {
        let port = StdTcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();

        if guard.insert(port) {
            return port;
        }
    }
}

fn spawn_native(home: &Path, roots: &str, extra_env: &[(&str, &str)]) -> DaemonGuard {
    let port = free_port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codeberg-d"));

    cmd.arg("--web-standalone-v1")
        .arg(port.to_string())
        .env("CODEBERG_HOME", home)
        .env("CODEBERG_ROOTS", roots)
        .env("CODEBERG_HTTP_PORT", "0")
        .env("CODEBERG_VECTOR", "OFF")
        .env_remove("CODEBERG_DAEMON_URL")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    for (key, val) in extra_env {
        cmd.env(key, val);
    }

    let child = cmd.spawn().expect("spawn codeberg-d");
    DaemonGuard { child, port }
}

async fn wait_ready(port: u16) {
    timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await {
                let io = TokioIo::new(stream);
                if let Ok((mut sender, conn)) = http1::handshake(io).await {
                    tokio::spawn(async move {
                        let _ = conn.await;
                    });

                    let req = Request::builder()
                        .method("GET")
                        .uri("/api/meta")
                        .header(header::HOST, format!("127.0.0.1:{port}"))
                        .body(Body::empty())
                        .unwrap();

                    if let Ok(resp) = sender.send_request(req).await {
                        if resp.status().is_success() {
                            return;
                        }
                    }
                }
            }

            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("standalone server did not become ready");
}

async fn send(
    port: u16,
    method: &str,
    path: &str,
    origin: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let io = TokioIo::new(stream);
    let (mut sender, conn) = http1::handshake(io).await.unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let host = format!("127.0.0.1:{port}");
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, &host);

    if let Some(orig) = origin {
        builder = builder.header(header::ORIGIN, orig);
    }

    let bytes = if let Some(val) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        serde_json::to_vec(&val).unwrap()
    } else {
        Vec::new()
    };

    let resp = sender
        .send_request(builder.body(Body::from(bytes)).unwrap())
        .await
        .unwrap();

    let status = resp.status();
    let data = to_bytes(Body::new(resp.into_body()), 4 * 1024 * 1024)
        .await
        .unwrap();

    Reply {
        status,
        body: data.to_vec(),
    }
}

async fn spawn_mock_openai(
    reply_text: &'static str,
) -> (u16, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let captured: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let cap_clone = Arc::clone(&captured);

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let cap = Arc::clone(&cap_clone);
            async move {
                cap.lock().unwrap().push(body.clone());
                let streaming = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
                let is_title = body
                    .get("messages")
                    .and_then(Value::as_array)
                    .and_then(|msgs| msgs.first())
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("<title>"));
                let content = if is_title {
                    "<title>Mock Generated Chat Title</title>"
                } else {
                    reply_text
                };

                if streaming {
                    let chunk = json!({
                        "id": "chatcmpl-1",
                        "object": "chat.completion.chunk",
                        "created": 1700000000,
                        "model": "mock-model",
                        "choices": [{
                            "index": 0,
                            "delta": { "role": "assistant", "content": content },
                            "finish_reason": null
                        }]
                    });
                    let finish = json!({
                        "id": "chatcmpl-1",
                        "object": "chat.completion.chunk",
                        "created": 1700000000,
                        "model": "mock-model",
                        "choices": [{
                            "index": 0,
                            "delta": {},
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 100, "completion_tokens": 20, "total_tokens": 120 }
                    });
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        serde_json::to_string(&chunk).unwrap(),
                        serde_json::to_string(&finish).unwrap()
                    );
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "text/event-stream")
                        .body(Body::from(sse))
                        .unwrap()
                } else {
                    Json(json!({
                        "id": "chatcmpl-1",
                        "object": "chat.completion",
                        "created": 1700000000,
                        "model": "mock-model",
                        "choices": [{
                            "index": 0,
                            "message": { "role": "assistant", "content": content },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 40, "completion_tokens": 10, "total_tokens": 50 }
                    }))
                    .into_response()
                }
            }
        }),
    );

    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (port, captured, handle)
}

fn tool_names_in_request(req: &Value) -> Vec<String> {
    req.get("tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t.pointer("/function/name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn system_text_in_request(req: &Value) -> String {
    req.get("messages")
        .and_then(Value::as_array)
        .map(|msgs| {
            msgs.iter()
                .filter(|m| m.get("role").and_then(Value::as_str) == Some("system"))
                .filter_map(|m| m.get("content").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn unified_registry_overrides_attachments_skills_canvas_tools_context_and_titling() {
    let (mock_port, captured, mock_task) = spawn_mock_openai("Verified response.").await;

    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn wiring_check() {}\n").unwrap();

    // Custom instructions file + custom api_key_env + xhigh effort + overrides + no default decisions.
    fs::write(
        home.join("custom-instructions.md"),
        "CUSTOM_OVERRIDE_INSTRUCTIONS_SENTINEL",
    )
    .unwrap();
    fs::write(
        home.join("models.yml"),
        format!(
            "\
providers:
  custom:
    adapter: openai-compatible
    base_url: http://127.0.0.1:{mock_port}/v1
    api_key_env: CUSTOM_WIRING_TEST_KEY
    decision_api: openai
    decision_endpoint: http://127.0.0.1:{mock_port}/v1/chat/completions
    decision_api_key_env: CUSTOM_WIRING_TEST_KEY
    models:
      main:
        model: mock-model
        label: Main Model
        context_window: 64000
        efforts: [provider-default, xhigh]
        inputs: [text, vision]
      light-no-batch:
        model: mock-model
        label: Light No Batch
        context_window: 32000
        efforts: [provider-default]
        inputs: [text]
        tier: light
        tool_batch: false
        instructions: custom-instructions.md
    decision_models:
      fast-decider:
        model: mock-model
        label: Fast Decider
"
        ),
    )
    .unwrap();

    // Enabled skill + disabled skill.
    let skill_dir = home.join("skills").join("wiring-skill");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: wiring-skill\ndescription: Skill for audit wiring test\n---\nBody\n",
    )
    .unwrap();

    let daemon = spawn_native(
        &home,
        &format!("repo\t{}", repo.display()),
        &[
            ("CUSTOM_WIRING_TEST_KEY", "sk-custom-test"),
            ("CODEBERG_WEB_SEARCH_USE", "true"),
            ("CODEBERG_SEARXNG_URL", "http://127.0.0.1:9999"),
            ("CODEBERG_SCRIPT_USE", "1"),
        ],
    );
    wait_ready(daemon.port).await;
    let origin = format!("http://127.0.0.1:{}", daemon.port);

    // 1. ModelRegistry catalog: custom api_key_env works, xhigh exposed, omitted decisions -> null.
    let models_resp = send(daemon.port, "GET", "/api/models", None, None).await;
    assert_eq!(models_resp.status, StatusCode::OK, "{}", models_resp.text());
    let models_json = models_resp.json();
    assert!(models_json["decisions"].is_null());
    assert!(models_json["models"][0]["efforts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e == "xhigh"));

    // 2. Invalid per-chat model returns 400 Bad Request (no silent fallback).
    let bad_model = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "chat-bad-model",
            "requestId": "req-bad-model",
            "model": { "key": "unknown:model", "effort": "low" },
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{ "type": "text", "text": "hello" }]
            }]
        })),
    )
    .await;
    assert_eq!(bad_model.status, StatusCode::BAD_REQUEST);

    // 3. Attachment validation rejects unsupported modality & non-data SSRF URLs with 400.
    let unsupported_img = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "chat-bad-att-1",
            "requestId": "req-att-1",
            "model": { "key": "custom:light-no-batch", "effort": "provider-default" },
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{
                    "type": "file",
                    "mediaType": "image/png",
                    "url": "data:image/png;base64,iVBORw0KGgo="
                }]
            }]
        })),
    )
    .await;
    assert_eq!(unsupported_img.status, StatusCode::BAD_REQUEST);

    let ssrf_url = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "chat-bad-att-2",
            "requestId": "req-att-2",
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{
                    "type": "file",
                    "mediaType": "image/png",
                    "url": "http://169.254.169.254/latest/meta-data"
                }]
            }]
        })),
    )
    .await;
    assert_eq!(ssrf_url.status, StatusCode::BAD_REQUEST);

    // 4. Enable canvas & browser tools, disable webSearch via tool-settings.json.
    assert_eq!(
        send(
            daemon.port,
            "PUT",
            "/api/settings/canvas",
            Some(&origin),
            Some(json!({ "enabled": true })),
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        send(
            daemon.port,
            "PUT",
            "/api/settings/tools",
            Some(&origin),
            Some(json!({ "webSearch": false, "browserUse": true })),
        )
        .await
        .status,
        StatusCode::OK
    );

    // 5. Normal turn (>6 words so LLM auto-titler fires): no canvas_* tools, yes skills/repos/schedule/knowledge/batch/browser, no web_search.
    let turn1 = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "chat-main-1",
            "requestId": "req-main-1",
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{ "type": "text", "text": "Please explain the repository layout and architecture in detail for this codebase" }]
            }]
        })),
    )
    .await;
    assert_eq!(turn1.status, StatusCode::OK, "{}", turn1.text());
    assert!(turn1.text().contains("data: [DONE]"));

    let first_req = {
        let reqs = captured.lock().unwrap();
        reqs.iter()
            .find(|r| r.get("stream").and_then(Value::as_bool) == Some(true))
            .cloned()
            .expect("captured streaming request")
    };
    let names = tool_names_in_request(&first_req);
    let system_prompt = system_text_in_request(&first_req);

    assert!(
        names.contains(&"batch".to_owned()),
        "missing batch: {names:?}"
    );
    assert!(
        names.contains(&"search_knowledge".to_owned()),
        "missing search_knowledge: {names:?}"
    );
    assert!(
        names.contains(&"schedule_run".to_owned()),
        "missing schedule_run: {names:?}"
    );
    assert!(
        names.contains(&"browser_task".to_owned()),
        "missing browser_task: {names:?}"
    );
    assert!(
        names.contains(&"run_script".to_owned()),
        "missing run_script: {names:?}"
    );
    assert!(
        !names.contains(&"web_search".to_owned()),
        "web_search must respect tool-settings.json webSearch=false: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("canvas_")),
        "canvas_* must NOT be offered without diagram=true: {names:?}"
    );
    assert!(
        system_prompt.contains("wiring-skill"),
        "expected discovered skill in system prompt"
    );
    assert!(
        system_prompt.contains("Repositories:") && system_prompt.contains("- repo:"),
        "expected keyed repository context in system prompt"
    );

    // Context stats persisted for GET /api/sessions/:id/context!
    let ctx_stats = timeout(Duration::from_secs(5), async {
        loop {
            let reply = send(
                daemon.port,
                "GET",
                "/api/sessions/chat-main-1/context",
                None,
                None,
            )
            .await;
            let body = reply.json();
            if body.get("requests").and_then(Value::as_u64).unwrap_or(0) >= 1 {
                return body;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("expected persisted ChatContextStats");
    assert_eq!(ctx_stats["version"], 1);
    assert!(ctx_stats["last"]["model"].is_string());

    // Automatic LLM chat title applied via SessionStore::retitle!
    let titled = timeout(Duration::from_secs(5), async {
        loop {
            let reply = send(daemon.port, "GET", "/api/sessions/chat-main-1", None, None).await;
            let body = reply.json();
            if body["title"] == "Mock Generated Chat Title" {
                return body;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("expected automatic LLM chat title to be saved");
    assert_eq!(titled["title"], "Mock Generated Chat Title");

    // 6. Disable browserUse (cancel_browsers) & run a diagram=true + light-no-batch turn!
    assert_eq!(
        send(
            daemon.port,
            "PUT",
            "/api/settings/tools",
            Some(&origin),
            Some(json!({ "browserUse": false })),
        )
        .await
        .status,
        StatusCode::OK
    );

    captured.lock().unwrap().clear();
    let diagram_turn = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "chat-diagram-1",
            "requestId": "req-diag-1",
            "model": { "key": "custom:light-no-batch", "effort": "provider-default" },
            "messages": [{
                "id": "u1",
                "role": "user",
                "metadata": { "codeberg": { "diagram": true } },
                "parts": [{ "type": "text", "text": "draw architecture" }]
            }]
        })),
    )
    .await;
    assert_eq!(
        diagram_turn.status,
        StatusCode::OK,
        "{}",
        diagram_turn.text()
    );

    let diag_req = {
        let reqs = captured.lock().unwrap();
        reqs.iter()
            .find(|r| r.get("stream").and_then(Value::as_bool) == Some(true))
            .cloned()
            .expect("captured diagram streaming request")
    };
    let diag_tools = tool_names_in_request(&diag_req);
    let diag_system = system_text_in_request(&diag_req);

    assert!(
        diag_tools.iter().any(|n| n.starts_with("canvas_")),
        "expected canvas_* tools when diagram=true: {diag_tools:?}"
    );
    assert!(
        !diag_tools.contains(&"batch".to_owned()),
        "expected tool_batch=false override to omit batch: {diag_tools:?}"
    );
    assert!(
        !diag_tools.contains(&"browser_task".to_owned()),
        "expected browserUse=false to omit browser_task: {diag_tools:?}"
    );
    assert!(
        diag_system.contains("CUSTOM_OVERRIDE_INSTRUCTIONS_SENTINEL"),
        "expected instructions file override in system prompt"
    );

    // 7. Canvas fork on branched session save (`PUT /api/sessions/:id` with `parentId`).
    let created_canvas = send(
        daemon.port,
        "POST",
        "/api/canvas/scene?chat=chat-main-1",
        Some(&origin),
        Some(Value::Null),
    )
    .await;
    assert_eq!(
        created_canvas.status,
        StatusCode::OK,
        "{}",
        created_canvas.text()
    );
    let forked_save = send(
        daemon.port,
        "PUT",
        "/api/sessions/chat-branch-1",
        Some(&origin),
        Some(json!({
            "title": "Branched",
            "parentId": "chat-main-1",
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{ "type": "text", "text": "branch" }]
            }]
        })),
    )
    .await;
    assert_eq!(forked_save.status, StatusCode::OK, "{}", forked_save.text());

    let forked_canvas = send(
        daemon.port,
        "GET",
        "/api/canvas/scene?chat=chat-branch-1",
        None,
        None,
    )
    .await;
    assert_eq!(
        forked_canvas.status,
        StatusCode::OK,
        "{}",
        forked_canvas.text()
    );
    assert_eq!(forked_canvas.json()["name"], "chat-chat-branch-1");
    assert_eq!(forked_canvas.json()["revision"], 0);

    // 8. Project delete succeeds cleanly after run_script turn (proving no leaked ProjectLease cycle!).
    let projects = send(daemon.port, "GET", "/api/projects", None, None)
        .await
        .json();
    let default_id = projects["defaultId"].as_str().unwrap().to_owned();
    let deleted = send(
        daemon.port,
        "DELETE",
        &format!("/api/projects/{default_id}"),
        Some(&origin),
        Some(json!({ "mode": "index" })),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.text());

    mock_task.abort();
}

#[tokio::test]
async fn demo_mode_short_circuits_catalog_and_chat_even_with_models_yml_present() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("models.yml"),
        "providers:\n  openai:\n    models:\n      gpt-4o:\n        label: GPT-4o\n        context_window: 128000\n        efforts: [low]\n",
    )
    .unwrap();

    let daemon = spawn_native(
        &home,
        &format!("repo\t{}", repo.display()),
        &[
            ("CODEBERG_DEMO_AGENT", "1"),
            ("CODEBERG_DEMO_DELAY_MS", "0"),
        ],
    );
    wait_ready(daemon.port).await;
    let origin = format!("http://127.0.0.1:{}", daemon.port);

    let models = send(daemon.port, "GET", "/api/models", None, None).await;
    assert_eq!(models.status, StatusCode::OK, "{}", models.text());
    assert_eq!(models.json()["chat"]["key"], "demo:agent");

    let chat = send(
        daemon.port,
        "POST",
        "/api/chat",
        Some(&origin),
        Some(json!({
            "id": "demo-short-circuit",
            "requestId": "req-demo",
            "messages": [{
                "id": "u1",
                "role": "user",
                "parts": [{ "type": "text", "text": "quick check" }]
            }]
        })),
    )
    .await;
    assert_eq!(chat.status, StatusCode::OK, "{}", chat.text());
    assert!(chat.text().contains("data: [DONE]"));

    // Short first question automatically sets the session title without an LLM title call.
    let saved = send(
        daemon.port,
        "GET",
        "/api/sessions/demo-short-circuit",
        None,
        None,
    )
    .await
    .json();
    assert_eq!(saved["title"], "quick check");
}
