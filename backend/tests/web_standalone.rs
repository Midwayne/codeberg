#![cfg(unix)]

mod common;

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

const TEST_TIMEOUT: Duration = Duration::from_secs(20);

fn free_port() -> u16 {
    let listener = StdTcpListener::bind(("127.0.0.1", 0)).expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn find_node() -> PathBuf {
    let out = Command::new("which")
        .arg("node")
        .output()
        .expect("locate node");
    assert!(out.status.success(), "node must be installed on PATH");
    PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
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

/// Returns all descendant PIDs of `root_pid` that run a Node binary.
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

fn spawn_standalone(
    home: &Path,
    roots: &str,
    extra_env: &[(&str, &str)],
    paired_stdin: Option<String>,
) -> DaemonGuard {
    let web_port = free_port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codeberg-d"));
    cmd.arg("--web-standalone-v1").arg(web_port.to_string());

    if paired_stdin.is_some() {
        cmd.arg("--paired-controls-v1");
    }

    cmd.env("CODEBERG_HOME", home)
        .env("CODEBERG_ROOTS", roots)
        .env("CODEBERG_HTTP_PORT", "0")
        .env("CODEBERG_VECTOR", "OFF")
        .env("CODEBERG_EXECUTION_ENGINE", "node")
        .env("CODEBERG_DEMO_AGENT", "1")
        .env("CODEBERG_NODE_BIN", find_node())
        .env(
            "CODEBERG_EXECUTION_SCRIPT",
            common::resolve_execution_bundle(),
        )
        .env_remove("CODEBERG_DAEMON_URL")
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    for (key, val) in extra_env {
        cmd.env(key, val);
    }

    if paired_stdin.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn().expect("spawn codeberg-d standalone");

    if let Some(handoff) = paired_stdin {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin
            .write_all(handoff.as_bytes())
            .expect("write paired control handoff");
        drop(stdin);
    }

    DaemonGuard { child, web_port }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[test]
fn capabilities_advertises_web_standalone_and_preserves_existing_keys() {
    let out = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
        .arg("--capabilities")
        .output()
        .expect("run --capabilities");
    assert!(out.status.success());

    let caps: Value = serde_json::from_slice(&out.stdout).expect("parse capabilities");
    assert_eq!(caps["backend"], "rust");
    assert_eq!(caps["agent_worker"], 1);
    assert_eq!(caps["web_socket"], 1);
    assert_eq!(caps["web_standalone"], 1);
    assert_eq!(caps["web_projects"], 1);
    assert_eq!(caps["web_tools_owner"], 1);
    assert_eq!(caps["web_paired_updates"], 1);
    assert_eq!(caps["web_model_writer"], 1);
}

#[tokio::test]
async fn standalone_local_routes_spawn_zero_node_processes() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn alpha() {}\n").unwrap();

    let daemon = spawn_standalone(
        &home,
        &format!("repo\t{}", repo.display()),
        &[("CODEBERG_DEMO_DELAY_MS", "0")],
        None,
    );
    wait_web_ready(daemon.web_port).await;

    let origin = format!("http://{}", daemon.host());

    // Create and edit a session purely in Rust.
    let put = send_http(
        daemon.web_port,
        "PUT",
        "/api/sessions/seed-local",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(
            serde_json::to_vec(&json!({
                "title": "Alpha Seed",
                "messages": [{
                    "id": "m1",
                    "role": "user",
                    "parts": [{ "type": "text", "text": "alpha beta gamma" }]
                }]
            }))
            .unwrap(),
        ),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK);

    let pin = send_http(
        daemon.web_port,
        "PUT",
        "/api/sessions/seed-local/pins/m1",
        &[("Origin", &origin)],
        None,
    )
    .await;
    assert_eq!(pin.status, StatusCode::OK);
    assert_eq!(pin.json()["messageIds"], json!(["m1"]));

    let unpin = send_http(
        daemon.web_port,
        "DELETE",
        "/api/sessions/seed-local/pins/m1",
        &[("Origin", &origin)],
        None,
    )
    .await;
    assert_eq!(unpin.status, StatusCode::OK);
    assert_eq!(unpin.json()["messageIds"], json!([]));

    let patch = send_http(
        daemon.web_port,
        "PATCH",
        "/api/sessions/seed-local",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(serde_json::to_vec(&json!({ "title": "Renamed Local", "pinned": true })).unwrap()),
    )
    .await;
    assert_eq!(patch.status, StatusCode::OK);

    for path in [
        "/",
        "/docs",
        "/api/projects",
        "/api/project/status",
        "/api/sessions",
        "/api/sessions/seed-local",
        "/api/sessions/seed-local?offset=0&limit=5",
        "/api/chat-search?q=alpha&scope=all",
        "/api/extensions",
        "/api/settings/themes",
        "/api/settings/canvas",
        "/api/settings/usage",
        "/api/settings/resources",
        "/api/settings/cleanup?olderThanDays=30",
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
        "/api/source?path=lib.rs&line=1",
        "/api/update",
    ] {
        let resp = send_http(daemon.web_port, "GET", path, &[], None).await;
        assert_eq!(resp.status, StatusCode::OK, "expected 200 on GET {path}");
    }

    let created_sched = send_http(
        daemon.web_port,
        "POST",
        "/api/schedules",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(
            serde_json::to_vec(&json!({
                "chatId": "seed-local",
                "prompt": "future check",
                "delay_seconds": 3600
            }))
            .unwrap(),
        ),
    )
    .await;
    assert_eq!(created_sched.status, StatusCode::CREATED);
    let sched_id = created_sched.json()["id"].as_str().unwrap().to_owned();

    let listed = send_http(daemon.web_port, "GET", "/api/schedules", &[], None).await;
    assert_eq!(listed.status, StatusCode::OK);
    assert!(listed
        .json()
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == sched_id));

    let deleted_sched = send_http(
        daemon.web_port,
        "DELETE",
        &format!("/api/schedules/{sched_id}"),
        &[("Origin", &origin)],
        None,
    )
    .await;
    assert_eq!(deleted_sched.status, StatusCode::OK);

    assert!(
        node_descendants(daemon.pid()).is_empty(),
        "local standalone routes must spawn ZERO node processes"
    );

    let status = daemon.stop_gracefully();
    assert!(
        status.success(),
        "expected clean SIGTERM exit, got {status}"
    );
}

#[tokio::test]
async fn chat_lazy_spawn_sse_persistence_reconnect_stop_and_idle_reclaim_json_and_sqlite() {
    for backend in ["json", "sqlite"] {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        let home = temp.path().join("home");
        fs::create_dir_all(&repo).unwrap();

        let daemon = spawn_standalone(
            &home,
            &format!("repo\t{}", repo.display()),
            &[
                ("CODEBERG_SESSION_BACKEND", backend),
                ("CODEBERG_EXECUTION_IDLE_MS", "1200"),
                ("CODEBERG_DEMO_DELAY_MS", "0"),
            ],
            None,
        );
        wait_web_ready(daemon.web_port).await;

        assert!(
            node_descendants(daemon.pid()).is_empty(),
            "store={backend}: no node before chat"
        );

        let origin = format!("http://{}", daemon.host());
        let submit = send_http(
            daemon.web_port,
            "POST",
            "/api/chat",
            &[("Origin", &origin), ("Content-Type", "application/json")],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-e2e",
                    "requestId": "turn-1",
                    "messages": [{
                        "id": "u1",
                        "role": "user",
                        "parts": [{ "type": "text", "text": "find chunk" }]
                    }]
                }))
                .unwrap(),
            ),
        )
        .await;

        assert_eq!(submit.status, StatusCode::OK, "store={backend}");
        assert_eq!(submit.headers["content-type"], "text/event-stream");
        assert_eq!(submit.headers["cache-control"], "no-cache");
        assert_eq!(submit.headers["x-vercel-ai-ui-message-stream"], "v1");
        assert_eq!(submit.headers["x-accel-buffering"], "no");
        let run_id = submit.headers["x-codeberg-run"]
            .to_str()
            .unwrap()
            .to_owned();
        assert!(!run_id.is_empty());
        assert!(submit.headers.contains_key("x-codeberg-status"));

        let sse = submit.text();
        assert!(
            sse.contains("data: [DONE]\n\n"),
            "missing SSE terminal marker"
        );
        let event_lines: Vec<&str> = sse
            .lines()
            .filter(|line| line.starts_with("data: ") && *line != "data: [DONE]")
            .collect();
        assert!(!event_lines.is_empty(), "expected SSE JSON events");
        for line in &event_lines {
            let _: Value = serde_json::from_str(&line[6..]).expect("valid SSE JSON chunk");
        }

        let nodes_after_first = node_descendants(daemon.pid());
        assert_eq!(
            nodes_after_first.len(),
            1,
            "store={backend}: expected exactly 1 warm node worker, got {nodes_after_first:?}"
        );
        let pid_1 = nodes_after_first[0];

        // Verify persisted transcript in SessionStore (and on-disk format).
        let saved = send_http(daemon.web_port, "GET", "/api/sessions/chat-e2e", &[], None).await;
        assert_eq!(saved.status, StatusCode::OK);
        let saved_json = saved.json();
        assert!(
            saved_json["messages"].as_array().unwrap().len() >= 2,
            "store={backend}: expected persisted assistant message"
        );

        let projects = send_http(daemon.web_port, "GET", "/api/projects", &[], None)
            .await
            .json();
        let default_id = projects["defaultId"].as_str().unwrap();
        let sessions_dir = home.join("projects").join(default_id).join("web-sessions");
        if backend == "sqlite" {
            assert!(sessions_dir.join("sessions.sqlite").exists());
        } else {
            assert!(sessions_dir.join("chat-e2e.json").exists());
        }

        // Verify run metadata + reconnect cursor `?after=1` + 204 for missing stream.
        let run_meta = send_http(
            daemon.web_port,
            "GET",
            &format!("/api/chat/chat-e2e/run?runId={run_id}"),
            &[],
            None,
        )
        .await;
        assert_eq!(run_meta.status, StatusCode::OK);
        let event_count = run_meta.json()["eventCount"].as_u64().unwrap();
        assert_eq!(event_count as usize, event_lines.len());

        let replay = send_http(
            daemon.web_port,
            "GET",
            &format!("/api/chat/chat-e2e/stream?runId={run_id}&after=1"),
            &[],
            None,
        )
        .await;
        assert_eq!(replay.status, StatusCode::OK);
        let replay_text = replay.text();
        let replay_lines: Vec<&str> = replay_text
            .lines()
            .filter(|line| line.starts_with("data: ") && *line != "data: [DONE]")
            .collect();
        assert_eq!(replay_lines.len(), event_lines.len().saturating_sub(1));

        let missing = send_http(
            daemon.web_port,
            "GET",
            "/api/chat/missing-chat/stream",
            &[],
            None,
        )
        .await;
        assert_eq!(missing.status, StatusCode::NO_CONTENT);

        // Warm follow-up turn on the SAME chat must reuse pid_1 and validate history!
        let prior_messages = saved_json["messages"].as_array().unwrap();
        let mut follow_up_messages = prior_messages.clone();
        follow_up_messages.push(json!({
            "id": "u-followup",
            "role": "user",
            "parts": [{ "type": "text", "text": "warm follow-up" }]
        }));

        let warm = send_http(
            daemon.web_port,
            "POST",
            "/api/chat",
            &[("Origin", &origin), ("Content-Type", "application/json")],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-e2e",
                    "requestId": "turn-warm",
                    "messages": follow_up_messages
                }))
                .unwrap(),
            ),
        )
        .await;
        assert_eq!(
            warm.status,
            StatusCode::OK,
            "store={backend}: warm follow-up failed: {}",
            warm.text()
        );
        assert!(warm.text().contains("data: [DONE]\n\n"));

        let nodes_after_warm = node_descendants(daemon.pid());
        assert_eq!(
            nodes_after_warm,
            vec![pid_1],
            "store={backend}: warm follow-up must reuse pid_1"
        );

        let saved_after_warm =
            send_http(daemon.web_port, "GET", "/api/sessions/chat-e2e", &[], None)
                .await
                .json();
        assert!(
            saved_after_warm["messages"].as_array().unwrap().len() >= 4,
            "store={backend}: expected 4+ persisted messages after follow-up"
        );

        // Wait past idle timeout -> Node child must exit cleanly!
        timeout(Duration::from_secs(8), async {
            loop {
                if node_descendants(daemon.pid()).is_empty() {
                    return;
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("idle node worker must be reclaimed");

        // Next chat transparently spawns a fresh Node PID (`pid_2 != pid_1`).
        let second = send_http(
            daemon.web_port,
            "POST",
            "/api/chat",
            &[("Origin", &origin), ("Content-Type", "application/json")],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-e2e-2",
                    "requestId": "turn-2",
                    "messages": [{
                        "id": "u2",
                        "role": "user",
                        "parts": [{ "type": "text", "text": "post idle turn" }]
                    }]
                }))
                .unwrap(),
            ),
        )
        .await;
        assert_eq!(second.status, StatusCode::OK);
        assert!(second.text().contains("data: [DONE]\n\n"));

        let nodes_after_second = node_descendants(daemon.pid());
        assert_eq!(nodes_after_second.len(), 1);
        let pid_2 = nodes_after_second[0];
        assert_ne!(pid_1, pid_2, "post-idle turn must spawn a fresh node PID");

        let exit = daemon.stop_gracefully();
        assert!(exit.success(), "clean shutdown expected");
    }
}

#[tokio::test]
async fn chat_stop_cancels_in_flight_demo_turn_cleanly() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    let daemon = spawn_standalone(
        &home,
        &format!("repo\t{}", repo.display()),
        &[("CODEBERG_DEMO_DELAY_MS", "250")],
        None,
    );
    wait_web_ready(daemon.web_port).await;

    let port = daemon.web_port;
    let origin = format!("http://{}", daemon.host());
    let origin_chat = origin.clone();

    let chat_task = tokio::spawn(async move {
        send_http(
            port,
            "POST",
            "/api/chat",
            &[
                ("Origin", &origin_chat),
                ("Content-Type", "application/json"),
            ],
            Some(
                serde_json::to_vec(&json!({
                    "id": "chat-stop",
                    "requestId": "req-stop",
                    "messages": [{
                        "id": "u1",
                        "role": "user",
                        "parts": [{ "type": "text", "text": "find chunk" }]
                    }]
                }))
                .unwrap(),
            ),
        )
        .await
    });

    sleep(Duration::from_millis(200)).await;

    let stop_resp = send_http(
        port,
        "POST",
        "/api/chat/chat-stop/stop",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(serde_json::to_vec(&json!({ "requestId": "req-stop" })).unwrap()),
    )
    .await;
    assert_eq!(stop_resp.status, StatusCode::OK);
    assert_eq!(stop_resp.json()["ok"], true);

    let chat_reply = timeout(TEST_TIMEOUT, chat_task)
        .await
        .expect("chat stream should finish after stop")
        .unwrap();
    assert_eq!(chat_reply.status, StatusCode::OK);
    assert!(chat_reply.text().contains("data: [DONE]\n\n"));

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
}

#[tokio::test]
async fn due_schedule_wakes_execution_worker_with_zero_browser_requests() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();

    // First bootstrap catalog to learn the canonical project ID, then stop daemon.
    let project_id = {
        let seed_daemon = spawn_standalone(
            &home,
            &format!("repo\t{}", repo.display()),
            &[("CODEBERG_DEMO_DELAY_MS", "0")],
            None,
        );
        wait_web_ready(seed_daemon.web_port).await;
        let catalog = send_http(seed_daemon.web_port, "GET", "/api/projects", &[], None)
            .await
            .json();
        let id = catalog["defaultId"].as_str().unwrap().to_owned();
        let _ = seed_daemon.stop_gracefully();
        id
    };

    // Pre-seed a saved chat and a due schedule on disk BEFORE restarting daemon.
    let sessions_dir = home.join("projects").join(&project_id).join("web-sessions");
    let sched_dir = sessions_dir.join(".schedules");
    fs::create_dir_all(&sched_dir).unwrap();

    let created = now_ms() - 5_000;
    fs::write(
        sessions_dir.join("sched-chat.json"),
        serde_json::to_vec_pretty(&json!({
            "id": "sched-chat",
            "title": "Scheduled Chat",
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
            "id": "sched-due-1",
            "chatId": "sched-chat",
            "sourceRunId": "src-run-1",
            "prompt": "follow up without browser tabs",
            "dueAt": now_ms() - 1_000,
            "status": "scheduled",
            "occurrence": 0,
            "createdAt": created
        }]))
        .unwrap(),
    )
    .unwrap();

    // Start daemon and make ZERO browser HTTP requests while the due schedule fires!
    let daemon = spawn_standalone(
        &home,
        &format!("repo\t{}", repo.display()),
        &[("CODEBERG_DEMO_DELAY_MS", "0")],
        None,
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
    .expect("due schedule should complete with zero browser requests");

    let saved: Value =
        serde_json::from_str(&fs::read_to_string(sessions_dir.join("sched-chat.json")).unwrap())
            .unwrap();
    let messages = saved["messages"].as_array().unwrap();
    assert!(
        messages.len() >= 3,
        "expected initial user + scheduled follow-up + assistant reply, got {}",
        messages.len()
    );
    assert_eq!(messages.last().unwrap()["role"], "assistant");

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
}

#[tokio::test]
async fn security_gates_project_isolation_and_paired_controls() {
    let temp = tempfile::tempdir().unwrap();
    let repo_a = temp.path().join("repo-a");
    let repo_b = temp.path().join("repo-b");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo_a).unwrap();
    fs::create_dir_all(&repo_b).unwrap();

    // Start lightweight mock search & update control servers for `--paired-controls-v1`.
    let search_token = "11".repeat(32);
    let update_token = "22".repeat(32);

    let search_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let search_port = search_listener.local_addr().unwrap().port();
    let search_app = Router::new().route(
        "/",
        get(|| async { Json(json!({ "status": "disabled" })) })
            .post(|| async { Json(json!({ "status": "disabled" })) }),
    );
    let search_task = tokio::spawn(async move {
        let _ = axum::serve(search_listener, search_app).await;
    });

    let update_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let update_port = update_listener.local_addr().unwrap().port();
    let update_app = Router::new()
        .route(
            "/",
            get(|| async {
                Json(json!({
                    "state": "idle",
                    "current": "0.1.0",
                    "automatic": true
                }))
            }),
        )
        .route(
            "/check",
            post(|| async {
                Json(json!({
                    "state": "idle",
                    "current": "0.1.0",
                    "automatic": true
                }))
            }),
        );
    let update_task = tokio::spawn(async move {
        let _ = axum::serve(update_listener, update_app).await;
    });

    let handoff = serde_json::to_string(&json!({
        "search": { "version": 1, "port": search_port, "token": search_token },
        "update": { "version": 1, "port": update_port, "token": update_token }
    }))
    .unwrap();

    let daemon = spawn_standalone(
        &home,
        &format!("a\t{}", repo_a.display()),
        &[],
        Some(handoff),
    );
    wait_web_ready(daemon.web_port).await;

    let origin = format!("http://{}", daemon.host());

    // 1. Paired controls wired natively in Rust.
    let upd = send_http(daemon.web_port, "GET", "/api/update", &[], None).await;
    assert_eq!(upd.status, StatusCode::OK);
    assert_eq!(upd.json()["state"], "idle");
    assert_eq!(upd.json()["current"], "0.1.0");

    let tools = send_http(daemon.web_port, "GET", "/api/settings/tools", &[], None).await;
    assert_eq!(tools.status, StatusCode::OK);
    assert_eq!(tools.json()["provider"], "managed");

    // 2. Host check (400), cross-origin check (403), content-type check (415).
    let bad_host = send_http(
        daemon.web_port,
        "GET",
        "/api/projects",
        &[("Host", "evil.example")],
        None,
    )
    .await;
    assert_eq!(bad_host.status, StatusCode::BAD_REQUEST);

    let cross_origin = send_http(
        daemon.web_port,
        "POST",
        "/api/projects",
        &[
            ("Origin", "https://evil.example"),
            ("Content-Type", "application/json"),
        ],
        Some(b"{}".to_vec()),
    )
    .await;
    assert_eq!(cross_origin.status, StatusCode::FORBIDDEN);

    let bad_ct = send_http(
        daemon.web_port,
        "POST",
        "/api/projects",
        &[("Origin", &origin), ("Content-Type", "text/plain")],
        Some(b"{}".to_vec()),
    )
    .await;
    assert_eq!(bad_ct.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    // 3. Project isolation: unknown -> 404, duplicate -> 400, separate stores for A & B.
    let unknown = send_http(
        daemon.web_port,
        "GET",
        "/api/sessions",
        &[("X-Codeberg-Project", "nonexistent")],
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    let dup = send_http(
        daemon.web_port,
        "GET",
        "/api/sessions",
        &[("X-Codeberg-Project", "p1"), ("X-Codeberg-Project", "p2")],
        None,
    )
    .await;
    assert_eq!(dup.status, StatusCode::BAD_REQUEST);

    let created = send_http(
        daemon.web_port,
        "POST",
        "/api/projects",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(
            serde_json::to_vec(&json!({
                "root": repo_b.to_str().unwrap(),
                "name": "Project B"
            }))
            .unwrap(),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let project_b = created.json()["id"].as_str().unwrap().to_owned();

    let save_a = send_http(
        daemon.web_port,
        "PUT",
        "/api/sessions/only-in-a",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(serde_json::to_vec(&json!({ "title": "A Only", "messages": [] })).unwrap()),
    )
    .await;
    assert_eq!(save_a.status, StatusCode::OK);

    let read_from_b = send_http(
        daemon.web_port,
        "GET",
        "/api/sessions/only-in-a",
        &[("X-Codeberg-Project", &project_b)],
        None,
    )
    .await;
    assert_eq!(read_from_b.status, StatusCode::NOT_FOUND);

    // Rename & delete Project B cleanly.
    let renamed = send_http(
        daemon.web_port,
        "PATCH",
        &format!("/api/projects/{project_b}"),
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(serde_json::to_vec(&json!({ "name": "Project B2" })).unwrap()),
    )
    .await;
    assert_eq!(renamed.status, StatusCode::OK);
    assert_eq!(renamed.json()["name"], "Project B2");

    let deleted = send_http(
        daemon.web_port,
        "DELETE",
        &format!("/api/projects/{project_b}"),
        &[("Origin", &origin), ("Content-Type", "application/json")],
        Some(serde_json::to_vec(&json!({ "mode": "all" })).unwrap()),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);

    let exit = daemon.stop_gracefully();
    assert!(exit.success());
    search_task.abort();
    update_task.abort();
}
