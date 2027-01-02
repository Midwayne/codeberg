#![cfg(unix)]

//! End-to-end HTTP regression tests for Wave C1 platform & runtime route fixes.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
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

fn spawn_server(
    home: &Path,
    repo: &Path,
    pass_positional_port: bool,
    extra_env: &[(&str, &str)],
) -> DaemonGuard {
    let port = free_port();
    let roots = format!("repo\t{}", repo.display());
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codeberg-d"));

    cmd.arg("--web-standalone-v1");
    if pass_positional_port {
        cmd.arg(port.to_string());
    } else {
        cmd.env("CODEBERG_WEB_PORT", port.to_string());
    }

    cmd.env("HOME", home)
        .env("CODEBERG_HOME", home)
        .env("CODEBERG_ROOTS", roots)
        .env("CODEBERG_HTTP_PORT", "0")
        .env("CODEBERG_VECTOR", "OFF")
        .env("CODEBERG_DEMO_AGENT", "1")
        .env_remove("CODEBERG_DAEMON_URL")
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    for (k, v) in extra_env {
        cmd.env(k, v);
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
    .expect("server did not start");
}

async fn send(
    port: u16,
    method: &str,
    path: &str,
    origin: Option<&str>,
    content_type: Option<&str>,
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

    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }

    let payload = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };

    let resp = sender
        .send_request(builder.body(payload).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = to_bytes(Body::new(resp.into_body()), 2 * 1024 * 1024)
        .await
        .unwrap();

    Reply {
        status,
        body: bytes.to_vec(),
    }
}

async fn active_project_dir(port: u16, home: &Path) -> PathBuf {
    let reply = send(port, "GET", "/api/projects", None, None, None).await;
    assert_eq!(reply.status, StatusCode::OK);
    let catalog = reply.json();
    let project_id = catalog["projects"][0]["id"]
        .as_str()
        .expect("project id")
        .to_owned();

    home.join("projects").join(project_id)
}

#[tokio::test]
async fn extensions_post_and_patch_import_toggle_and_reject_traversal_and_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let server = spawn_server(&home, &repo, true, &[]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let project_dir = active_project_dir(server.port, &home).await;

    // 1. POST /api/extensions imports a project skill and returns 201.
    let skill_doc = "---\nname: review-helper\ndescription: Checks pull requests.\n---\nBody.\n";
    let add_skill = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "scope": "project",
            "name": "review-helper",
            "content": skill_doc,
        })),
    )
    .await;
    assert_eq!(
        add_skill.status,
        StatusCode::CREATED,
        "{}",
        add_skill.text()
    );
    assert!(project_dir
        .join("skills")
        .join("review-helper")
        .join("SKILL.md")
        .is_file());

    // Duplicate skill name is rejected.
    let dup = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "scope": "project",
            "name": "review-helper",
            "content": skill_doc,
        })),
    )
    .await;
    assert_eq!(dup.status, StatusCode::BAD_REQUEST);

    // Scope "user" is accepted and listed as global scope.
    let user_doc = "---\nname: user-helper\ndescription: User scoped skill.\n---\nBody.\n";
    let add_user_skill = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "scope": "user",
            "name": "user-helper",
            "content": user_doc,
        })),
    )
    .await;
    assert_eq!(add_user_skill.status, StatusCode::CREATED);

    // Path traversal name is rejected.
    let traversal = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "scope": "project",
            "name": "../escape",
            "content": "---\nname: ../escape\ndescription: Bad.\n---\nBody.\n",
        })),
    )
    .await;
    assert_eq!(traversal.status, StatusCode::BAD_REQUEST);

    // Symlinked skill directory is refused with 409 and outside dir stays untouched.
    std::os::unix::fs::symlink(&outside, project_dir.join("skills").join("linked-skill")).unwrap();
    let symlink_skill = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "scope": "project",
            "name": "linked-skill",
            "content": "---\nname: linked-skill\ndescription: Symlink attack.\n---\nBody.\n",
        })),
    )
    .await;
    assert_eq!(symlink_skill.status, StatusCode::CONFLICT);
    assert!(!outside.join("SKILL.md").exists());

    // 2. POST /api/extensions adds an MCP server entry.
    let add_mcp = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "mcp",
            "scope": "project",
            "name": "local-mcp",
            "config": { "command": "echo", "args": ["ok"] },
        })),
    )
    .await;
    assert_eq!(add_mcp.status, StatusCode::CREATED, "{}", add_mcp.text());

    // 3. PATCH /api/extensions toggles skill and MCP and returns updated snapshot JSON.
    let disable_skill = send(
        server.port,
        "PATCH",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "skill",
            "name": "review-helper",
            "enabled": false,
        })),
    )
    .await;
    assert_eq!(
        disable_skill.status,
        StatusCode::OK,
        "{}",
        disable_skill.text()
    );
    let snap = disable_skill.json();
    let skill_row = snap["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "review-helper")
        .expect("review-helper in snapshot");
    assert_eq!(skill_row["enabled"], false);
    assert!(project_dir.join("skills-disabled.json").is_file());

    let disable_mcp = send(
        server.port,
        "PATCH",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "mcp",
            "name": "local-mcp",
            "enabled": false,
        })),
    )
    .await;
    assert_eq!(disable_mcp.status, StatusCode::OK, "{}", disable_mcp.text());
    let mcp_snap = disable_mcp.json();
    let mcp_row = mcp_snap["mcps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "local-mcp")
        .expect("local-mcp in snapshot");
    assert_eq!(mcp_row["enabled"], false);
    assert!(project_dir.join("mcp-disabled.json").is_file());

    let reenable_mcp = send(
        server.port,
        "PATCH",
        "/api/extensions",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "kind": "mcp",
            "name": "local-mcp",
            "enabled": true,
        })),
    )
    .await;
    assert_eq!(reenable_mcp.status, StatusCode::OK);
    let reenabled_row = reenable_mcp.json()["mcps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "local-mcp")
        .unwrap()
        .clone();
    assert_eq!(reenabled_row["enabled"], true);

    // Cross-origin and missing Content-Type guards on PATCH/POST.
    let cross_origin = send(
        server.port,
        "PATCH",
        "/api/extensions",
        Some("https://attacker.example"),
        Some("application/json"),
        Some(json!({ "kind": "mcp", "name": "local-mcp", "enabled": false })),
    )
    .await;
    assert_eq!(cross_origin.status, StatusCode::FORBIDDEN);

    let missing_ct = send(
        server.port,
        "POST",
        "/api/extensions",
        Some(&origin),
        None,
        Some(json!({ "kind": "skill", "scope": "project", "name": "x", "content": "y" })),
    )
    .await;
    assert_eq!(missing_ct.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn schedules_list_cancel_and_subagents_match_wire_contract() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();

    let server = spawn_server(&home, &repo, true, &[]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let project_dir = active_project_dir(server.port, &home).await;

    // Seed a chat session.
    let seed = send(
        server.port,
        "PUT",
        "/api/sessions/sched-chat",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "title": "Schedule Wire Test",
            "messages": []
        })),
    )
    .await;
    assert_eq!(seed.status, StatusCode::OK);

    // Create a scheduled run.
    let created = send(
        server.port,
        "POST",
        "/api/schedules",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "chatId": "sched-chat",
            "prompt": "follow up later",
            "delay_seconds": 3600
        })),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let sched_id = created.json()["id"].as_str().unwrap().to_owned();

    // Seed two durable background jobs: one with output.results and one with neither output nor progress.
    let jobs_dir = project_dir
        .join("web-sessions")
        .join(".jobs")
        .join("sched-chat");
    fs::create_dir_all(&jobs_dir).unwrap();

    let bg_with_results = "11111111111111111111111111111111";
    let bg_empty = "22222222222222222222222222222222";

    fs::write(
        jobs_dir.join(format!("{bg_with_results}.json")),
        serde_json::to_vec(&json!({
            "chatId": "sched-chat",
            "sourceRunId": "run-1",
            "id": bg_with_results,
            "fingerprint": "fp-1",
            "tool": "run_subagents",
            "args": { "tasks": [] },
            "status": "completed",
            "createdAt": 1700000000000i64,
            "output": { "results": [{ "task": "audit", "summary": "ok" }] }
        }))
        .unwrap(),
    )
    .unwrap();

    fs::write(
        jobs_dir.join(format!("{bg_empty}.json")),
        serde_json::to_vec(&json!({
            "chatId": "sched-chat",
            "sourceRunId": "run-2",
            "id": bg_empty,
            "fingerprint": "fp-2",
            "tool": "run_subagents",
            "args": { "tasks": [] },
            "status": "completed",
            "createdAt": 1700000001000i64
        }))
        .unwrap(),
    )
    .unwrap();

    // GET /api/schedules must omit all unset optional fields (no JSON null values).
    let list_reply = send(server.port, "GET", "/api/schedules", None, None, None).await;
    assert_eq!(list_reply.status, StatusCode::OK);
    let rows = list_reply.json();
    let arr = rows.as_array().expect("schedule array");

    let sched_row = arr
        .iter()
        .find(|row| row["id"] == sched_id)
        .expect("scheduled run row")
        .as_object()
        .unwrap();
    for absent in [
        "kind",
        "backgroundStatus",
        "everySeconds",
        "afterToolCallId",
        "backgroundJobIds",
        "model",
        "lastRunId",
        "error",
        "activeRun",
    ] {
        assert!(
            !sched_row.contains_key(absent),
            "scheduled row must omit unset field {absent}: {sched_row:?}"
        );
    }

    let bg_row = arr
        .iter()
        .find(|row| row["id"] == bg_with_results)
        .expect("background job row")
        .as_object()
        .unwrap();
    assert_eq!(bg_row["kind"], "background");
    assert_eq!(bg_row["backgroundStatus"], "completed");
    assert_eq!(bg_row["status"], "completed");
    assert_eq!(bg_row["lastRunId"], "run-1");
    for absent in [
        "dueAt",
        "everySeconds",
        "afterToolCallId",
        "backgroundJobIds",
        "model",
        "error",
        "activeRun",
        "finishedAt",
    ] {
        assert!(
            !bg_row.contains_key(absent),
            "background row must omit unset field {absent}: {bg_row:?}"
        );
    }

    // POST /api/schedules/:id/cancel on a background job includes kind: "background".
    let cancel_bg = send(
        server.port,
        "POST",
        &format!("/api/schedules/{bg_with_results}/cancel"),
        Some(&origin),
        Some("application/json"),
        Some(json!({})),
    )
    .await;
    assert_eq!(cancel_bg.status, StatusCode::OK);
    let cancel_json = cancel_bg.json();
    assert_eq!(cancel_json["id"], bg_with_results);
    assert_eq!(cancel_json["kind"], "background");
    assert_eq!(cancel_json["stopping"], false);

    // GET /api/schedules/:id/subagents returns { id, status, results } and omits null error.
    let sub_ok = send(
        server.port,
        "GET",
        &format!("/api/schedules/{bg_with_results}/subagents?chat=sched-chat"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(sub_ok.status, StatusCode::OK);
    let sub_json = sub_ok.json();
    assert_eq!(sub_json["status"], "completed");
    assert_eq!(sub_json["results"][0]["task"], "audit");
    assert!(!sub_json.as_object().unwrap().contains_key("error"));

    // Job with no progress/output still returns results: [] (never null).
    let sub_empty = send(
        server.port,
        "GET",
        &format!("/api/schedules/{bg_empty}/subagents?chat=sched-chat"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(sub_empty.status, StatusCode::OK);
    let empty_json = sub_empty.json();
    assert_eq!(empty_json["status"], "completed");
    assert_eq!(empty_json["results"], json!([]));
    assert!(!empty_json.as_object().unwrap().contains_key("error"));
}

#[tokio::test]
async fn session_patch_accepts_xhigh_effort() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();

    let server = spawn_server(&home, &repo, true, &[]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);

    let put = send(
        server.port,
        "PUT",
        "/api/sessions/effort-chat",
        Some(&origin),
        Some("application/json"),
        Some(json!({ "title": "Effort Test", "messages": [] })),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK);

    let patch = send(
        server.port,
        "PATCH",
        "/api/sessions/effort-chat",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "model": { "key": "openai:gpt-5", "effort": "xhigh" }
        })),
    )
    .await;
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.text());

    let loaded = send(
        server.port,
        "GET",
        "/api/sessions/effort-chat",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(loaded.status, StatusCode::OK);
    assert_eq!(loaded.json()["model"]["effort"], "xhigh");
}

#[tokio::test]
async fn meta_gates_learning_capability_on_codeberg_learning_use() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();

    // First boot with CODEBERG_LEARNING_USE=true to discover project dir and seed learning settings.
    let server_enabled = spawn_server(&home, &repo, true, &[("CODEBERG_LEARNING_USE", "true")]);
    wait_ready(server_enabled.port).await;
    let project_dir = active_project_dir(server_enabled.port, &home).await;
    let learning_dir = project_dir.join("learning");
    fs::create_dir_all(&learning_dir).unwrap();
    fs::write(
        learning_dir.join("settings.json"),
        r#"{"enabled":true,"history":true,"historyCapture":true}"#,
    )
    .unwrap();

    let meta_on = send(server_enabled.port, "GET", "/api/meta", None, None, None).await;
    assert_eq!(meta_on.status, StatusCode::OK);
    assert_eq!(meta_on.json()["capabilities"]["learning"], true);
    drop(server_enabled);

    // Reboot with CODEBERG_LEARNING_USE=false: /api/meta must report capabilities.learning == false.
    let server_disabled = spawn_server(&home, &repo, true, &[("CODEBERG_LEARNING_USE", "false")]);
    wait_ready(server_disabled.port).await;

    let meta_off = send(server_disabled.port, "GET", "/api/meta", None, None, None).await;
    assert_eq!(meta_off.status, StatusCode::OK);
    assert_eq!(meta_off.json()["capabilities"]["learning"], false);
}

#[tokio::test]
async fn cleanup_unlinks_safely_and_does_not_follow_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let outside_secret = outside.join("keep.md");
    fs::write(&outside_secret, "do not delete").unwrap();

    let server = spawn_server(&home, &repo, true, &[]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let project_dir = active_project_dir(server.port, &home).await;

    let services_dir = project_dir
        .join("learning")
        .join("knowledge")
        .join("services");
    fs::create_dir_all(&services_dir).unwrap();
    let real_file = services_dir.join("old-note.md");
    fs::write(&real_file, "stale knowledge").unwrap();
    std::os::unix::fs::symlink(&outside_secret, services_dir.join("linked-note.md")).unwrap();

    // Ensure mtime is strictly older than cutoff when olderThanDays == 0.
    sleep(Duration::from_millis(50)).await;

    let cleanup = send(
        server.port,
        "POST",
        "/api/settings/cleanup",
        Some(&origin),
        Some("application/json"),
        Some(json!({
            "olderThanDays": 0,
            "categories": ["knowledge"]
        })),
    )
    .await;
    assert_eq!(cleanup.status, StatusCode::OK, "{}", cleanup.text());
    let summary = cleanup.json();
    assert_eq!(summary["deleted"], 1);
    assert!(!real_file.exists());
    assert!(outside_secret.exists());
}

#[tokio::test]
async fn standalone_bind_uses_codeberg_web_port_when_positional_port_omitted() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();

    let server = spawn_server(&home, &repo, false, &[]);
    wait_ready(server.port).await;

    let meta = send(server.port, "GET", "/api/meta", None, None, None).await;
    assert_eq!(meta.status, StatusCode::OK);
}
