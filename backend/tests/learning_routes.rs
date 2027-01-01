#![cfg(unix)]

//! End-to-end HTTP tests for `/api/learning/**` and direct `local_views::learning` schema parity.

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use codeberg_d::local_views::learning::{
    export_dataset, read_conversation_feedback, read_evaluation_report, read_evaluations_dashboard,
    read_learning_settings, read_learning_status, read_review_candidate, read_review_dashboard,
};
use codeberg_learning::learning::{DatasetStore, EventStore, RepositoryVersion};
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
    headers: HeaderMap,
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

fn spawn_server(home: &Path, repo: &Path, extra_env: &[(&str, &str)]) -> DaemonGuard {
    let port = free_port();
    let roots = format!("repo\t{}", repo.display());
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codeberg-d"));

    cmd.arg("--web-standalone-v1")
        .arg(port.to_string())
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
    let headers = resp.headers().clone();
    let data = to_bytes(Body::new(resp.into_body()), 4 * 1024 * 1024)
        .await
        .unwrap();

    Reply {
        status,
        headers,
        body: data.to_vec(),
    }
}

async fn project_learning_dir(home: &Path, port: u16) -> PathBuf {
    let resp = send(port, "GET", "/api/projects", None, None).await;
    assert_eq!(resp.status, StatusCode::OK);

    let default_id = resp.json()["defaultId"].as_str().unwrap().to_owned();
    home.join("projects").join(default_id).join("learning")
}

fn sample_session_messages() -> Value {
    json!([
        {
            "id": "u1",
            "role": "user",
            "parts": [{ "type": "text", "text": "Where is chunking implemented?" }]
        },
        {
            "id": "a1",
            "role": "assistant",
            "parts": [
                {
                    "type": "tool-search_code",
                    "toolCallId": "tc1",
                    "input": { "query": "chunking" },
                    "output": {
                        "results": [
                            {
                                "repo": "repo",
                                "path": "backend/src/chunk.rs",
                                "symbol": "chunk_file",
                                "start_line": 1,
                                "snippet": "pub fn chunk_file() {}"
                            }
                        ]
                    }
                },
                {
                    "type": "text",
                    "text": "Chunking is implemented in backend/src/chunk.rs inside chunk_file."
                }
            ],
            "metadata": { "model": "demo:scripted" }
        }
    ])
}

#[tokio::test]
async fn learning_routes_end_to_end_and_local_views_parity() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("chunk.rs"), "pub fn chunk_file() {}\n").unwrap();

    let server = spawn_server(&home, &repo, &[]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let learning_dir = project_learning_dir(&home, server.port).await;

    // 1. CSRF rejection across mutating routes.
    for (method, path) in [
        ("PUT", "/api/learning/settings"),
        ("PATCH", "/api/learning/settings"),
        ("POST", "/api/learning/feedback"),
        ("POST", "/api/learning/evaluations"),
        ("POST", "/api/learning/dreaming"),
        ("POST", "/api/learning/codebase"),
    ] {
        let resp = send(
            server.port,
            method,
            path,
            Some("https://evil.example"),
            Some(json!({})),
        )
        .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(resp.headers[header::CACHE_CONTROL], "no-store");
    }

    // 2. Settings GET/PUT/PATCH + validation + local_views parity.
    let bad = send(
        server.port,
        "PATCH",
        "/api/learning/settings",
        Some(&origin),
        Some(json!({ "unknownKey": true })),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    let patched = send(
        server.port,
        "PATCH",
        "/api/learning/settings",
        Some(&origin),
        Some(json!({ "historyCapture": false })),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(patched.json()["historyCapture"], false);
    assert!(
        !read_learning_settings(&learning_dir)
            .unwrap()
            .settings
            .history_capture
    );

    // 3. Feedback 409 while paused, then re-enable and verify 400/404/201 + superseding.
    let paused_fb = send(
        server.port,
        "POST",
        "/api/learning/feedback",
        Some(&origin),
        Some(json!({
            "conversation_id": "chat-1",
            "message_id": "a1",
            "rating": 3,
            "label": "solved"
        })),
    )
    .await;
    assert_eq!(paused_fb.status, StatusCode::CONFLICT);

    let restored = send(
        server.port,
        "PUT",
        "/api/learning/settings",
        Some(&origin),
        Some(json!({ "historyCapture": true })),
    )
    .await;
    assert_eq!(restored.status, StatusCode::OK);

    let bad_fb = send(
        server.port,
        "POST",
        "/api/learning/feedback",
        Some(&origin),
        Some(json!({
            "conversation_id": "chat-1",
            "message_id": "a1",
            "rating": 3,
            "label": "not_useful"
        })),
    )
    .await;
    assert_eq!(bad_fb.status, StatusCode::BAD_REQUEST);

    let missing_fb = send(
        server.port,
        "POST",
        "/api/learning/feedback",
        Some(&origin),
        Some(json!({
            "conversation_id": "missing-chat",
            "message_id": "a1",
            "rating": 3,
            "label": "solved"
        })),
    )
    .await;
    assert_eq!(missing_fb.status, StatusCode::NOT_FOUND);

    let seeded = send(
        server.port,
        "PUT",
        "/api/sessions/chat-1",
        Some(&origin),
        Some(json!({
            "title": "Chunking check",
            "messages": sample_session_messages(),
        })),
    )
    .await;
    assert_eq!(seeded.status, StatusCode::OK);

    let created_fb = send(
        server.port,
        "POST",
        "/api/learning/feedback",
        Some(&origin),
        Some(json!({
            "conversation_id": "chat-1",
            "message_id": "a1",
            "rating": 3,
            "label": "solved",
            "reason": "Found the exact file"
        })),
    )
    .await;
    assert_eq!(created_fb.status, StatusCode::CREATED);
    assert_eq!(created_fb.json()["feedback"]["label"], "solved");
    let job_id = created_fb.json()["jobId"].as_str().unwrap().to_owned();

    // Verify local_views::learning feedback & live LearningWorker job draining!
    let view_fb = read_conversation_feedback(&learning_dir, "chat-1", Some("a1")).unwrap();
    assert_eq!(view_fb["label"], "solved");
    assert_eq!(view_fb["rating"], 3);

    let single_job = send(
        server.port,
        "GET",
        &format!("/api/learning/status?job_id={job_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(single_job.status, StatusCode::OK);
    assert_eq!(single_job.json()["job_id"], job_id);

    // Wait for the background LearningWorker to drain queued extraction jobs.
    let settled_status = timeout(Duration::from_secs(10), async {
        loop {
            let reply = send(server.port, "GET", "/api/learning/status", None, None).await;
            assert_eq!(reply.status, StatusCode::OK);
            let body = reply.json();

            if body["working"] == false && body["active"].as_u64().unwrap_or(0) == 0 {
                return body;
            }

            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("LearningWorker must drain queued feedback jobs");

    let view_status = read_learning_status(&learning_dir, None).unwrap();
    assert_eq!(settled_status, view_status);
    assert!(
        settled_status["completed"].as_u64().unwrap_or(0) >= 1,
        "expected LearningWorker to complete queued jobs: {settled_status}"
    );

    let activity = send(
        server.port,
        "GET",
        "/api/learning/status?view=activity",
        None,
        None,
    )
    .await;
    assert_eq!(activity.json()["working"], false);

    // 4. Verify review dashboard/detail/promote/dismiss parity (candidates extracted by worker).
    let events = EventStore::new(learning_dir.clone());
    let datasets = DatasetStore::new(events.clone());
    let attempts = events.read_events().unwrap();
    let int_id = attempts
        .iter()
        .find_map(|ev| match ev {
            codeberg_learning::learning::LearningEvent::AttemptRecorded { attempt, .. } => {
                Some(attempt.interaction_id.clone())
            }
            _ => None,
        })
        .unwrap();

    let extracted = datasets.extract(&int_id, None).unwrap();
    assert!(!extracted.is_empty());

    let dashboard = send(server.port, "GET", "/api/learning/review", None, None).await;
    assert_eq!(dashboard.status, StatusCode::OK);
    let local_dashboard = read_review_dashboard(&learning_dir).unwrap();
    assert_eq!(
        dashboard.json()["stats"]["ready"],
        local_dashboard.stats.ready
    );
    assert!(local_dashboard.stats.ready >= 2);

    let retrieval_id = extracted
        .iter()
        .find(|e| e.kind == codeberg_learning::learning::DatasetKind::Retrieval)
        .unwrap()
        .id
        .clone();
    let sft_id = extracted
        .iter()
        .find(|e| e.kind == codeberg_learning::learning::DatasetKind::Sft)
        .unwrap()
        .id
        .clone();

    let cand_http = send(
        server.port,
        "GET",
        &format!("/api/learning/review/{retrieval_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(cand_http.status, StatusCode::OK);
    assert_eq!(
        Some(cand_http.json()),
        read_review_candidate(&learning_dir, &retrieval_id).unwrap()
    );

    let promoted = send(
        server.port,
        "POST",
        &format!("/api/learning/review/{retrieval_id}"),
        Some(&origin),
        Some(json!({
            "decision": "eval",
            "oracle": {
                "files": ["backend/src/chunk.rs"],
                "repositories": ["repo"]
            }
        })),
    )
    .await;
    assert_eq!(promoted.status, StatusCode::CREATED);
    assert_eq!(promoted.json()["state"], "eval");

    let dismissed = send(
        server.port,
        "POST",
        &format!("/api/learning/review/{sft_id}"),
        Some(&origin),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(dismissed.status, StatusCode::CREATED);
    assert_eq!(dismissed.json()["state"], "dismissed");

    // 5. Evaluations POST (run + enqueue) & GET parity.
    let eval_run = send(
        server.port,
        "POST",
        "/api/learning/evaluations",
        Some(&origin),
        Some(json!({
            "example_id": retrieval_id,
            "candidate_model": "demo:scripted",
            "output": "backend/src/chunk.rs",
            "hits": [{ "repo": "repo", "path": "backend/src/chunk.rs" }],
            "success": true
        })),
    )
    .await;
    assert_eq!(eval_run.status, StatusCode::CREATED);
    let eval_id = eval_run.json()["id"].as_str().unwrap().to_owned();

    let eval_view = read_evaluation_report(&learning_dir, &eval_id)
        .unwrap()
        .unwrap();
    assert_eq!(eval_view["id"], eval_id);
    assert_eq!(eval_view["status"], "completed");

    let eval_list = send(server.port, "GET", "/api/learning/evaluations", None, None).await;
    assert_eq!(eval_list.status, StatusCode::OK);
    let local_evals = read_evaluations_dashboard(&learning_dir).unwrap();
    assert_eq!(eval_list.json(), local_evals);

    let queued = send(
        server.port,
        "POST",
        "/api/learning/evaluations",
        Some(&origin),
        Some(json!({})),
    )
    .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED);
    let queued_jobs = queued.json()["queued"].as_array().unwrap().clone();
    assert_eq!(queued_jobs.len(), 1);
    let queued_eval_id = queued_jobs[0]["interaction_id"].as_str().unwrap();
    assert!(
        queued_eval_id.starts_with("evaluation-"),
        "expected evaluation-<24 hex> job key, got {queued_eval_id}"
    );
    assert!(
        learning_dir
            .join("evaluations")
            .join("tasks")
            .join(format!("{queued_eval_id}.json"))
            .is_file(),
        "expected EvaluationTask persisted for {queued_eval_id}"
    );

    // 6. Export parity + Knowledge/Dreaming/Codebase/Portable gating.
    let exported_eval = send(
        server.port,
        "GET",
        "/api/learning/export?type=eval",
        None,
        None,
    )
    .await;
    assert_eq!(exported_eval.status, StatusCode::OK);
    assert!(!exported_eval.text().is_empty());
    assert_eq!(export_dataset(&learning_dir, "eval").unwrap().len(), 1);

    let bad_export = send(
        server.port,
        "GET",
        "/api/learning/export?type=nope",
        None,
        None,
    )
    .await;
    assert_eq!(bad_export.status, StatusCode::BAD_REQUEST);

    assert_eq!(
        send(server.port, "GET", "/api/learning/knowledge", None, None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        send(server.port, "GET", "/api/learning/dreaming", None, None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        send(
            server.port,
            "POST",
            "/api/learning/dreaming",
            Some(&origin),
            Some(json!({})),
        )
        .await
        .status,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        send(
            server.port,
            "POST",
            "/api/learning/codebase",
            Some(&origin),
            None,
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(server.port, "GET", "/api/learning/portable", None, None)
            .await
            .status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            server.port,
            "GET",
            "/api/learning/portable/status",
            None,
            None
        )
        .await
        .status,
        StatusCode::CONFLICT
    );

    // Enable portable + codebase study -> KnowledgeEngine is wired end-to-end.
    let enable_opt_in = send(
        server.port,
        "PATCH",
        "/api/learning/settings",
        Some(&origin),
        Some(json!({ "portable": true, "codebaseLearnings": true })),
    )
    .await;
    assert_eq!(enable_opt_in.status, StatusCode::OK);

    // With the default native engine and CODEBERG_DEMO_AGENT=1, KnowledgeEngine starts study in background.
    let study = send(
        server.port,
        "POST",
        "/api/learning/codebase",
        Some(&origin),
        None,
    )
    .await;
    assert_eq!(study.status, StatusCode::ACCEPTED);
    assert_eq!(study.json()["status"], "studying");

    let mut final_study = Value::Null;
    for _ in 0..400 {
        let poll = send(server.port, "GET", "/api/learning/codebase", None, None).await;
        assert_eq!(poll.status, StatusCode::OK);
        final_study = poll.json();
        if final_study["status"] == "ready" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(final_study["status"], "ready");
    let portable = send(
        server.port,
        "GET",
        "/api/learning/portable?format=json",
        None,
        None,
    )
    .await;
    assert_eq!(portable.status, StatusCode::OK);
    assert_eq!(
        send(
            server.port,
            "GET",
            "/api/learning/portable?format=xml",
            None,
            None,
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );

    // Pausing datasets blocks POST /api/learning/evaluations with 409.
    let pause_datasets = send(
        server.port,
        "PATCH",
        "/api/learning/settings",
        Some(&origin),
        Some(json!({ "datasets": false })),
    )
    .await;
    assert_eq!(pause_datasets.status, StatusCode::OK);
    assert_eq!(
        send(
            server.port,
            "POST",
            "/api/learning/evaluations",
            Some(&origin),
            Some(json!({})),
        )
        .await
        .status,
        StatusCode::CONFLICT
    );

    let _ = RepositoryVersion {
        path: repo.display().to_string(),
        branch: None,
        commit: None,
    };
}

#[tokio::test]
async fn env_disable_returns_404_for_all_learning_routes() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let repo = temp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();

    let server = spawn_server(&home, &repo, &[("CODEBERG_LEARNING_USE", "false")]);
    wait_ready(server.port).await;
    let origin = format!("http://127.0.0.1:{}", server.port);

    for path in [
        "/api/learning",
        "/api/learning/status",
        "/api/learning/settings",
    ] {
        let resp = send(server.port, "GET", path, None, None).await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "GET {path}");
    }

    let fb = send(
        server.port,
        "POST",
        "/api/learning/feedback",
        Some(&origin),
        Some(json!({
            "conversation_id": "chat-1",
            "message_id": "a1",
            "rating": 3,
            "label": "solved"
        })),
    )
    .await;
    assert_eq!(fb.status, StatusCode::NOT_FOUND);

    let evals = send(
        server.port,
        "POST",
        "/api/learning/evaluations",
        Some(&origin),
        Some(json!({})),
    )
    .await;
    assert_eq!(evals.status, StatusCode::NOT_FOUND);
}
