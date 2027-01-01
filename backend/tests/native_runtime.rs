#![cfg(unix)]

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::TcpListener as StdTcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

const TEST_TIMEOUT: Duration = Duration::from_secs(20);

fn free_port() -> u16 {
    let listener = StdTcpListener::bind(("127.0.0.1", 0)).expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

struct DaemonGuard {
    child: Child,
    web_port: u16,
}

impl DaemonGuard {
    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.web_port)
    }

    fn stop_gracefully(mut self) -> std::process::ExitStatus {
        send_sigterm(self.child.id());

        let deadline = std::time::Instant::now() + Duration::from_secs(10);

        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait daemon") {
                return status;
            }

            if std::time::Instant::now() >= deadline {
                let _ = self.child.kill();
                return self.child.wait().expect("wait killed daemon");
            }

            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            send_sigterm(self.child.id());
            let deadline = std::time::Instant::now() + Duration::from_secs(3);

            while std::time::Instant::now() < deadline {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }

                std::thread::sleep(Duration::from_millis(30));
            }

            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn send_sigterm(pid: u32) {
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .stderr(Stdio::null())
        .status();
}

fn is_node_binary(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let lower = lower.strip_suffix(" (deleted)").unwrap_or(&lower);
    let base = Path::new(lower)
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or(lower);

    if matches!(base, "node" | "nodejs") {
        return true;
    }

    base.strip_prefix("node").is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    })
}

fn proc_is_node(proc_dir: &Path, status_name: &str) -> bool {
    if is_node_binary(status_name) {
        return true;
    }

    if let Ok(exe) = fs::read_link(proc_dir.join("exe")) {
        if exe.to_str().is_some_and(is_node_binary) {
            return true;
        }
    }

    if let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) {
        let argv0 = cmdline.split(|&b| b == 0).next().unwrap_or_default();

        if std::str::from_utf8(argv0).is_ok_and(is_node_binary) {
            return true;
        }
    }

    false
}

fn collect_process_table() -> (HashMap<u32, Vec<u32>>, HashSet<u32>) {
    let mut children_by_ppid: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut node_pids: HashSet<u32> = HashSet::new();

    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(pid) = name.parse::<u32>() else {
                continue;
            };
            let proc_dir = entry.path();
            let Ok(status) = fs::read_to_string(proc_dir.join("status")) else {
                continue;
            };

            let mut proc_name = String::new();
            let mut ppid = 0u32;
            let mut is_zombie = false;

            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("Name:") {
                    proc_name = rest.trim().to_owned();
                } else if let Some(rest) = line.strip_prefix("State:") {
                    is_zombie = rest.trim_start().starts_with('Z');
                } else if let Some(rest) = line.strip_prefix("PPid:") {
                    ppid = rest.trim().parse().unwrap_or(0);
                }
            }

            if is_zombie {
                continue;
            }

            children_by_ppid.entry(ppid).or_default().push(pid);

            if proc_is_node(&proc_dir, &proc_name) {
                node_pids.insert(pid);
            }
        }

        return (children_by_ppid, node_pids);
    }

    let Ok(output) = Command::new("ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .output()
    else {
        return (children_by_ppid, node_pids);
    };

    if !output.status.success() {
        return (children_by_ppid, node_pids);
    }

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.split_whitespace();
        let (Some(pid_str), Some(ppid_str), Some(comm)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(ppid)) = (pid_str.parse::<u32>(), ppid_str.parse::<u32>()) else {
            continue;
        };

        children_by_ppid.entry(ppid).or_default().push(pid);

        if is_node_binary(comm) {
            node_pids.insert(pid);
        }
    }

    (children_by_ppid, node_pids)
}

fn node_descendants(root_pid: u32) -> Vec<u32> {
    let (children_by_ppid, node_pids) = collect_process_table();
    let mut visited = HashSet::new();
    let mut stack = vec![root_pid];
    let mut nodes = Vec::new();

    while let Some(current) = stack.pop() {
        if let Some(children) = children_by_ppid.get(&current) {
            for &child in children {
                if visited.insert(child) {
                    if node_pids.contains(&child) {
                        nodes.push(child);
                    }

                    stack.push(child);
                }
            }
        }
    }

    nodes.sort_unstable();
    nodes
}

struct HttpReply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl HttpReply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|err| {
            panic!(
                "invalid JSON ({err}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn send_http(
    port: u16,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: Option<Vec<u8>>,
) -> HttpReply {
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect standalone listener");
    let io = TokioIo::new(stream);
    let (mut sender, conn) = http1::handshake(io).await.expect("http1 handshake");

    tokio::spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder().method(method).uri(path);
    let has_host = extra_headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("host"));

    if !has_host {
        builder = builder.header(header::HOST, format!("127.0.0.1:{port}"));
    }

    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }

    let req = builder
        .body(Body::from(body.unwrap_or_default()))
        .expect("build request");

    let resp = sender.send_request(req).await.expect("send request");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(Body::new(resp.into_body()), 4 * 1024 * 1024)
        .await
        .expect("read body");

    HttpReply {
        status,
        headers,
        body: bytes.to_vec(),
    }
}

async fn wait_web_ready(port: u16) {
    timeout(Duration::from_secs(10), async {
        loop {
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                return;
            }

            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("standalone web listener did not become ready in time");
}

fn spawn_native(home: &Path, roots: &str, extra_env: &[(&str, &str)]) -> DaemonGuard {
    let web_port = free_port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codeberg-d"));
    cmd.arg("--web-standalone-v1").arg(web_port.to_string());

    // Pure-Rust standalone runtime never requires Node or an execution script.
    cmd.env("CODEBERG_HOME", home)
        .env("CODEBERG_ROOTS", roots)
        .env("CODEBERG_HTTP_PORT", "0")
        .env("CODEBERG_VECTOR", "OFF")
        .env_remove("CODEBERG_EXECUTION_SCRIPT")
        .env_remove("CODEBERG_DAEMON_URL")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    for (key, val) in extra_env {
        cmd.env(key, val);
    }

    let child = cmd.spawn().expect("spawn native codeberg-d");

    DaemonGuard { child, web_port }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn wait_for_usage_kind(port: u16, kind: &str) -> Value {
    timeout(Duration::from_secs(5), async {
        loop {
            let reply = send_http(port, "GET", "/api/settings/usage", &[], None).await;
            let body = reply.json();

            if body["kinds"][kind]["requests"].as_u64().unwrap_or(0) >= 1 {
                return body;
            }

            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected usage records for kind={kind}"))
}

#[tokio::test]
async fn native_default_chat_tool_call_persistence_reconnect_and_usage() {
    for backend in ["json", "sqlite"] {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        let home = temp.path().join("home");
        fs::create_dir_all(&repo).unwrap();
        fs::write(
            repo.join("widget.rs"),
            "pub fn quantum_widget_needle() -> &'static str { \"found-in-process\" }\n",
        )
        .unwrap();

        let daemon = spawn_native(
            &home,
            &format!("repo\t{}", repo.display()),
            &[
                ("CODEBERG_DEMO_AGENT", "1"),
                ("CODEBERG_DEMO_DELAY_MS", "0"),
                ("CODEBERG_SESSION_BACKEND", backend),
                (
                    "CODEBERG_EXECUTION_SCRIPT",
                    "/nonexistent/should-never-run.js",
                ),
            ],
        );
        wait_web_ready(daemon.web_port).await;

        assert!(node_descendants(daemon.pid()).is_empty());

        let origin = format!("http://{}", daemon.host());
        let submit = send_http(
            daemon.web_port,
            "POST",
            "/api/chat",
            &[("Origin", &origin), ("Content-Type", "application/json")],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-native",
                    "requestId": "req-1",
                    "messages": [{
                        "id": "u1",
                        "role": "user",
                        "parts": [{ "type": "text", "text": "find quantum_widget_needle" }]
                    }]
                }))
                .unwrap(),
            ),
        )
        .await;

        assert_eq!(
            submit.status,
            StatusCode::OK,
            "store={backend}: {}",
            submit.text()
        );
        assert_eq!(submit.headers["content-type"], "text/event-stream");
        assert_eq!(submit.headers["x-vercel-ai-ui-message-stream"], "v1");
        let run_id = submit.headers["x-codeberg-run"]
            .to_str()
            .unwrap()
            .to_owned();
        let sse = submit.text();

        assert!(sse.contains("data: [DONE]\n\n"), "missing SSE done marker");
        assert!(
            sse.contains("quantum_widget_needle"),
            "expected in-process grep hit for needle in SSE stream: {sse}"
        );
        assert!(
            sse.contains("found-in-process"),
            "expected file line content from in-process grep tool: {sse}"
        );
        assert!(
            node_descendants(daemon.pid()).is_empty(),
            "store={backend}: zero Node descendants allowed"
        );

        let saved = send_http(
            daemon.web_port,
            "GET",
            "/api/sessions/chat-native",
            &[],
            None,
        )
        .await
        .json();
        assert!(saved["messages"].as_array().unwrap().len() >= 2);

        let projects = send_http(daemon.web_port, "GET", "/api/projects", &[], None)
            .await
            .json();
        let default_id = projects["defaultId"].as_str().unwrap();
        let sessions_dir = home.join("projects").join(default_id).join("web-sessions");

        if backend == "sqlite" {
            assert!(sessions_dir.join("sessions.sqlite").exists());
        } else {
            assert!(sessions_dir.join("chat-native.json").exists());
        }

        let run_meta = send_http(
            daemon.web_port,
            "GET",
            &format!("/api/chat/chat-native/run?runId={run_id}"),
            &[],
            None,
        )
        .await
        .json();
        let tools = run_meta["tools"].as_array().expect("run tools array");
        assert!(
            tools.iter().any(|item| item["toolName"] == "grep"),
            "expected grep tool observation, got {tools:?}"
        );

        let event_lines = sse
            .lines()
            .filter(|line| line.starts_with("data: ") && *line != "data: [DONE]")
            .count();
        assert_eq!(
            run_meta["eventCount"].as_u64().unwrap() as usize,
            event_lines
        );

        let replay = send_http(
            daemon.web_port,
            "GET",
            &format!("/api/chat/chat-native/stream?runId={run_id}&after=1"),
            &[],
            None,
        )
        .await;
        assert_eq!(replay.status, StatusCode::OK);
        let replay_lines = replay
            .text()
            .lines()
            .filter(|line| line.starts_with("data: ") && *line != "data: [DONE]")
            .count();
        assert_eq!(replay_lines, event_lines.saturating_sub(1));

        let missing = send_http(
            daemon.web_port,
            "GET",
            "/api/chat/no-such-chat/stream",
            &[],
            None,
        )
        .await;
        assert_eq!(missing.status, StatusCode::NO_CONTENT);

        // Warm follow-up validates persisted server history.
        let mut follow_up = saved["messages"].as_array().unwrap().clone();
        follow_up.push(json!({
            "id": "u2",
            "role": "user",
            "parts": [{ "type": "text", "text": "plain follow up check" }]
        }));

        let warm = send_http(
            daemon.web_port,
            "POST",
            "/api/chat",
            &[("Origin", &origin), ("Content-Type", "application/json")],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-native",
                    "requestId": "req-2",
                    "messages": follow_up
                }))
                .unwrap(),
            ),
        )
        .await;
        assert_eq!(warm.status, StatusCode::OK, "{}", warm.text());
        assert!(warm.text().contains("data: [DONE]\n\n"));

        let saved_after = send_http(
            daemon.web_port,
            "GET",
            "/api/sessions/chat-native",
            &[],
            None,
        )
        .await
        .json();
        assert!(saved_after["messages"].as_array().unwrap().len() >= 4);

        let usage = wait_for_usage_kind(daemon.web_port, "chat").await;
        assert!(usage["kinds"]["chat"]["requests"].as_u64().unwrap() >= 2);
        assert!(node_descendants(daemon.pid()).is_empty());

        let exit = daemon.stop_gracefully();
        assert!(exit.success());
    }
}

#[tokio::test]
async fn native_mid_stream_stop_preserves_partial_text_with_zero_node() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let daemon = spawn_native(
        &home,
        &format!("repo\t{}", repo.display()),
        &[
            ("CODEBERG_DEMO_AGENT", "1"),
            ("CODEBERG_DEMO_DELAY_MS", "200"),
        ],
    );
    wait_web_ready(daemon.web_port).await;

    let port = daemon.web_port;
    let origin = format!("http://{}", daemon.host());
    let payload = serde_json::to_vec(&json!({
        "id": "chat-stop-native",
        "requestId": "req-stop",
        "messages": [{
            "id": "u1",
            "role": "user",
            "parts": [{ "type": "text", "text": "plain write a detailed demo answer" }]
        }]
    }))
    .unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let raw_req = format!(
        "POST /api/chat HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(raw_req.as_bytes()).await.unwrap();
    stream.write_all(&payload).await.unwrap();

    let mut reader = BufReader::new(stream);
    let mut collected = String::new();
    let mut stop_sent = false;
    let mut saw_text_delta = false;

    timeout(TEST_TIMEOUT, async {
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line).await.unwrap();

            if read == 0 {
                break;
            }

            collected.push_str(&line);

            if line.contains("\"type\":\"text-delta\"") {
                saw_text_delta = true;

                if !stop_sent {
                    stop_sent = true;
                    let stop = send_http(
                        port,
                        "POST",
                        "/api/chat/chat-stop-native/stop",
                        &[("Origin", &origin), ("Content-Type", "application/json")],
                        Some(serde_json::to_vec(&json!({ "requestId": "req-stop" })).unwrap()),
                    )
                    .await;
                    assert_eq!(stop.status, StatusCode::OK);
                    assert_eq!(stop.json()["ok"], true);
                }
            }
        }
    })
    .await
    .expect("stream must terminate after stop");

    assert!(saw_text_delta, "expected partial text-delta before stop");
    assert!(collected.contains("data: [DONE]"));
    assert!(collected.contains("\"type\":\"abort\""));

    let saved = send_http(port, "GET", "/api/sessions/chat-stop-native", &[], None)
        .await
        .json();
    let messages = saved["messages"].as_array().unwrap();
    assert!(
        messages.len() >= 2,
        "expected persisted partial assistant turn"
    );
    let assistant_text: String = messages[1]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect();
    assert!(
        !assistant_text.is_empty(),
        "expected partial assistant text preserved after stop"
    );
    assert!(node_descendants(daemon.pid()).is_empty());

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
}

#[tokio::test]
async fn native_due_schedule_executes_without_browser_or_node() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let project_id = {
        let seed = spawn_native(
            &home,
            &format!("repo\t{}", repo.display()),
            &[
                ("CODEBERG_DEMO_AGENT", "1"),
                ("CODEBERG_DEMO_DELAY_MS", "0"),
            ],
        );
        wait_web_ready(seed.web_port).await;
        let catalog = send_http(seed.web_port, "GET", "/api/projects", &[], None)
            .await
            .json();
        let id = catalog["defaultId"].as_str().unwrap().to_owned();
        let _ = seed.stop_gracefully();
        id
    };

    let sessions_dir = home.join("projects").join(&project_id).join("web-sessions");
    let sched_dir = sessions_dir.join(".schedules");
    fs::create_dir_all(&sched_dir).unwrap();

    let created = now_ms() - 5_000;
    fs::write(
        sessions_dir.join("sched-native.json"),
        serde_json::to_vec_pretty(&json!({
            "id": "sched-native",
            "title": "Native Schedule",
            "createdAt": created,
            "updatedAt": created,
            "messages": [{
                "id": "u0",
                "role": "user",
                "parts": [{ "type": "text", "text": "initial message" }]
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    fs::write(
        sched_dir.join("queue.json"),
        serde_json::to_vec_pretty(&json!([{
            "id": "sched-native-1",
            "chatId": "sched-native",
            "sourceRunId": "src-native-1",
            "prompt": "plain scheduled native check",
            "dueAt": now_ms() - 1_000,
            "status": "scheduled",
            "occurrence": 0,
            "createdAt": created
        }]))
        .unwrap(),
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

    timeout(TEST_TIMEOUT, async {
        loop {
            if let Ok(raw) = fs::read_to_string(sched_dir.join("queue.json")) {
                if let Ok(jobs) = serde_json::from_str::<Value>(&raw) {
                    if jobs[0]["status"] == "completed" {
                        return;
                    }
                }
            }

            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("native schedule must complete without browser requests");

    let saved: Value =
        serde_json::from_str(&fs::read_to_string(sessions_dir.join("sched-native.json")).unwrap())
            .unwrap();
    let messages = saved["messages"].as_array().unwrap();
    assert!(messages.len() >= 3);
    assert_eq!(messages.last().unwrap()["role"], "assistant");
    assert!(node_descendants(daemon.pid()).is_empty());

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
}

#[tokio::test]
async fn native_theme_generation_uses_genai_against_mock_openai_sse_server() {
    let theme_json = json!({
        "name": "Nordic Slate",
        "palette": {
            "bg": "#0f172a",
            "fg": "#e2e8f0",
            "accent": "#38bdf8"
        }
    });
    let fenced = format!(
        "```json\n{}\n```",
        serde_json::to_string(&theme_json).unwrap()
    );

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mock_port = listener.local_addr().unwrap().port();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let content = fenced.clone();
            async move {
                let streaming = body.get("stream").and_then(Value::as_bool).unwrap_or(false);

                if streaming {
                    let chunk = json!({
                        "id": "chatcmpl-theme-1",
                        "object": "chat.completion.chunk",
                        "created": 1700000000,
                        "model": "mock-theme",
                        "choices": [{
                            "index": 0,
                            "delta": { "role": "assistant", "content": content },
                            "finish_reason": null
                        }]
                    });
                    let finish = json!({
                        "id": "chatcmpl-theme-1",
                        "object": "chat.completion.chunk",
                        "created": 1700000000,
                        "model": "mock-theme",
                        "choices": [{
                            "index": 0,
                            "delta": {},
                            "finish_reason": "stop"
                        }],
                        "usage": {
                            "prompt_tokens": 42,
                            "completion_tokens": 28,
                            "total_tokens": 70
                        }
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
                        "id": "chatcmpl-theme-1",
                        "object": "chat.completion",
                        "created": 1700000000,
                        "model": "mock-theme",
                        "choices": [{
                            "index": 0,
                            "message": { "role": "assistant", "content": content },
                            "finish_reason": "stop"
                        }],
                        "usage": {
                            "prompt_tokens": 42,
                            "completion_tokens": 28,
                            "total_tokens": 70
                        }
                    }))
                    .into_response()
                }
            }
        }),
    );

    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("models.yml"),
        format!(
            "providers:\n  openai:\n    adapter: openai-compatible\n    base_url: http://127.0.0.1:{mock_port}/v1\n    api_key_env: OPENAI_API_KEY\n    models:\n      mock-theme:\n        model: mock-theme\n        label: Mock Theme\n        context_window: 32000\n        efforts:\n          - provider-default\n        inputs:\n          - text\n"
        ),
    )
    .unwrap();

    let daemon = spawn_native(
        &home,
        &format!("repo\t{}", repo.display()),
        &[("OPENAI_API_KEY", "sk-local-test")],
    );
    wait_web_ready(daemon.web_port).await;

    let origin = format!("http://{}", daemon.host());
    let resp = send_http(
        daemon.web_port,
        "POST",
        "/api/themes/generate",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(
            serde_json::to_vec(&json!({
                "prompt": "calm nordic slate theme",
                "animated": false
            }))
            .unwrap(),
        ),
    )
    .await;

    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["theme"]["palette"]["accent"], "#38bdf8");

    let usage = wait_for_usage_kind(daemon.web_port, "chat").await;
    assert_eq!(usage["kinds"]["chat"]["requests"].as_u64().unwrap(), 1);
    assert!(node_descendants(daemon.pid()).is_empty());

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
    server_task.abort();
}

#[tokio::test]
async fn native_codebase_study_runs_in_process_and_records_usage() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(
        repo.join("architecture.rs"),
        "pub fn study_architecture_symbol() {}\n",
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
    wait_web_ready(daemon.web_port).await;

    let origin = format!("http://{}", daemon.host());
    let enable = send_http(
        daemon.web_port,
        "PUT",
        "/api/learning/settings",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(
            serde_json::to_vec(&json!({
                "enabled": true,
                "codebaseLearnings": true
            }))
            .unwrap(),
        ),
    )
    .await;
    assert_eq!(enable.status, StatusCode::OK, "{}", enable.text());

    let study = send_http(
        daemon.web_port,
        "POST",
        "/api/learning/codebase",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(b"{}".to_vec()),
    )
    .await;
    assert_eq!(study.status, StatusCode::ACCEPTED, "{}", study.text());
    assert_eq!(study.json()["status"], "studying");

    let mut study_json = Value::Null;
    for _ in 0..400 {
        let poll = send_http(daemon.web_port, "GET", "/api/learning/codebase", &[], None).await;
        assert_eq!(poll.status, StatusCode::OK, "{}", poll.text());
        study_json = poll.json();
        if study_json["status"] == "ready" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    assert_eq!(study_json["status"], "ready");
    assert!(!study_json["notes"].as_str().unwrap_or_default().is_empty());
    assert_eq!(study_json["model"], "demo:agent");

    let projects = send_http(daemon.web_port, "GET", "/api/projects", &[], None)
        .await
        .json();
    let default_id = projects["defaultId"].as_str().unwrap();
    let record_path = home
        .join("projects")
        .join(default_id)
        .join("learning")
        .join("codebase-learnings.json");
    let persisted: Value = serde_json::from_str(&fs::read_to_string(record_path).unwrap()).unwrap();
    assert_eq!(persisted["status"], "ready");

    let usage = wait_for_usage_kind(daemon.web_port, "learning").await;
    assert!(usage["kinds"]["learning"]["requests"].as_u64().unwrap() >= 1);
    assert!(node_descendants(daemon.pid()).is_empty());

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
}
