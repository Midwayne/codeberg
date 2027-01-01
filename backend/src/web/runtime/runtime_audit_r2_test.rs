//! Round-2 audit regression tests for BrowserHub scoping, preview body limit, learning gates,
//! dreaming portable sync, and retired SSE MCP rejection.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use codeberg_agent::tools::browser::{BrowserConfig, BrowserTaskOptions, BrowserUsageSink};
use codeberg_d::session_store::{SessionStore, StoreMode, UpsertInput};
use codeberg_learning::knowledge::{
    DreamingChange, DreamingReport, DreamingStatus, KnowledgeArtifact,
};
use codeberg_learning::learning::{EventStore, JobKind, JobStatus, LearningRuntime};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use super::bridges::native_exec::executor::record_learning_session;
use super::bridges::native_exec::tools_subagents::UsageLedgerBrowserSink;
use super::config::StandaloneEnv;
use super::controls::BrowserHub;
use super::{router, RuntimeHub};

const PORT: u16 = 48098;
const HOST: &str = "127.0.0.1:48098";

const MOCK_BROWSER_WORKER_PY: &str = r#"
import json, sys

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    req = json.loads(line)
    if req.get("close"):
        break
    out = {
        "status": "completed",
        "result": "ok",
        "urls": ["https://example.com"],
        "keepOpen": bool(req.get("keepOpen")),
        "usage": {
            "inputTokens": 120,
            "outputTokens": 40,
            "cacheReadTokens": 15,
            "cacheWriteTokens": 27,
        },
    }
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
    if not req.get("keepOpen"):
        break
"#;

fn build_test_hub(home: &Path, roots: &str) -> (Arc<RuntimeHub>, axum::Router) {
    let (app, registry) =
        codeberg_d::startup_with_registry(home, roots, None).expect("startup registry");
    let app = codeberg_d::monitor(app, home).expect("monitor");

    let env = StandaloneEnv {
        web_root: None,
        store_mode: StoreMode::Json,
        demo_mode: true,
        default_model: None,
        extensions_env: BTreeMap::new(),
        user_home: home.to_path_buf(),
    };

    let hub = RuntimeHub::new(home.to_path_buf(), PORT, registry, app, env, None, None);
    let web = router(Arc::clone(&hub), PORT);

    (hub, web)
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

fn delete_req(uri: &str) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, format!("http://{HOST}"))
        .body(Body::empty())
        .unwrap()
}

fn mock_browser_config(
    usage_dir: &Path,
    project_id: &str,
    chat_id: &str,
    model_key: &str,
    failed: &Arc<AtomicU64>,
) -> BrowserConfig {
    let sink: Arc<dyn BrowserUsageSink> = Arc::new(UsageLedgerBrowserSink {
        usage_dir: usage_dir.to_path_buf(),
        project_id: project_id.to_owned(),
        chat_id: chat_id.to_owned(),
        model_key: model_key.to_owned(),
        failed_usage_writes: Arc::clone(failed),
    });

    let mut cfg = BrowserConfig::new("openai", "gpt-5")
        .with_enabled(true)
        .with_vision(true)
        .with_has_vision(true)
        .with_headless(true)
        .with_worker_command(["python3", "-u", "-c", MOCK_BROWSER_WORKER_PY])
        .with_usage_sink(sink);
    cfg.default_project_id = project_id.to_owned();
    cfg.default_chat_id = chat_id.to_owned();

    if let Ok(path) = std::env::var("PATH") {
        cfg = cfg.with_env_var("PATH", path);
    }

    cfg
}

async fn read_usage_events(usage_dir: &Path, expected: usize) -> Vec<Value> {
    for _ in 0..40 {
        let mut events = Vec::new();

        if let Ok(entries) = fs::read_dir(usage_dir) {
            for entry in entries.flatten() {
                if let Ok(content) = fs::read_to_string(entry.path()) {
                    for line in content.lines().filter(|line| !line.trim().is_empty()) {
                        events.push(serde_json::from_str(line).unwrap());
                    }
                }
            }
        }

        if events.len() >= expected {
            return events;
        }

        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    panic!(
        "timed out waiting for {expected} usage events in {}",
        usage_dir.display()
    );
}

#[tokio::test]
async fn browser_hub_scopes_supervisors_and_records_cache_write_tokens() {
    let temp = tempfile::tempdir().unwrap();
    let usage_dir = temp.path().join("usage");
    let failed = Arc::new(AtomicU64::new(0));
    let hub = BrowserHub::new();

    let sup_a1 = hub.get_or_create(
        "proj-a",
        "chat-1",
        "model-fast",
        mock_browser_config(&usage_dir, "proj-a", "chat-1", "model-fast", &failed),
    );
    let sup_a1_again = hub.get_or_create(
        "proj-a",
        "chat-1",
        "model-fast",
        mock_browser_config(&usage_dir, "proj-a", "chat-1", "model-fast", &failed),
    );
    let sup_b1 = hub.get_or_create(
        "proj-b",
        "chat-1",
        "model-fast",
        mock_browser_config(&usage_dir, "proj-b", "chat-1", "model-fast", &failed),
    );
    let sup_a2 = hub.get_or_create(
        "proj-a",
        "chat-2",
        "model-fast",
        mock_browser_config(&usage_dir, "proj-a", "chat-2", "model-fast", &failed),
    );
    let sup_a1_alt_key = hub.get_or_create(
        "proj-a",
        "chat-1",
        "model-deep",
        mock_browser_config(&usage_dir, "proj-a", "chat-1", "model-deep", &failed),
    );

    assert!(Arc::ptr_eq(&sup_a1, &sup_a1_again));
    assert!(!Arc::ptr_eq(&sup_a1, &sup_b1));
    assert!(!Arc::ptr_eq(&sup_a1, &sup_a2));
    assert!(!Arc::ptr_eq(&sup_a1, &sup_a1_alt_key));

    let cancel = CancellationToken::new();
    sup_a1
        .run_task(
            "proj-a",
            "chat-1",
            "visit a",
            BrowserTaskOptions::default(),
            cancel.clone(),
        )
        .await
        .unwrap();
    sup_b1
        .run_task(
            "proj-b",
            "chat-1",
            "visit b",
            BrowserTaskOptions::default(),
            cancel,
        )
        .await
        .unwrap();

    let events = read_usage_events(&usage_dir, 2).await;
    assert_eq!(events.len(), 2);

    let proj_a = events
        .iter()
        .find(|ev| ev["project"] == "proj-a")
        .expect("proj-a browser usage");
    let proj_b = events
        .iter()
        .find(|ev| ev["project"] == "proj-b")
        .expect("proj-b browser usage");

    assert_eq!(proj_a["chatId"], "chat-1");
    assert_eq!(proj_a["key"], "model-fast");
    assert_eq!(proj_a["cacheWriteTokens"], 27);
    assert_eq!(proj_b["chatId"], "chat-1");
    assert_eq!(proj_b["cacheWriteTokens"], 27);

    hub.shutdown_all().await;
}

#[tokio::test]
async fn delete_session_closes_retained_chat_browser_and_removes_hub_entry() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn demo() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots);
    let project_id = hub.resolve_project_id(None).await.unwrap();

    for chat_id in ["chat-del", "chat-keep"] {
        let resp = app
            .clone()
            .oneshot(json_req(
                "PUT",
                &format!("/api/sessions/{chat_id}"),
                json!({ "title": chat_id, "messages": [] }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let usage_dir = home.join("usage");
    let sup_del = hub.browsers.get_or_create(
        &project_id,
        "chat-del",
        "gpt",
        mock_browser_config(
            &usage_dir,
            &project_id,
            "chat-del",
            "gpt",
            &hub.failed_usage_writes,
        ),
    );
    let sup_keep = hub.browsers.get_or_create(
        &project_id,
        "chat-keep",
        "gpt",
        mock_browser_config(
            &usage_dir,
            &project_id,
            "chat-keep",
            "gpt",
            &hub.failed_usage_writes,
        ),
    );

    let keep_opts = BrowserTaskOptions {
        session_id: None,
        keep_open: Some(true),
    };
    let cancel = CancellationToken::new();
    sup_del
        .run_task(
            &project_id,
            "chat-del",
            "stay open",
            keep_opts.clone(),
            cancel.clone(),
        )
        .await
        .unwrap();
    sup_keep
        .run_task(&project_id, "chat-keep", "stay open", keep_opts, cancel)
        .await
        .unwrap();

    assert_eq!(
        sup_del.list_sessions(&project_id, "chat-del").await.len(),
        1
    );
    assert_eq!(
        sup_keep.list_sessions(&project_id, "chat-keep").await.len(),
        1
    );

    let del_resp = app
        .clone()
        .oneshot(delete_req("/api/sessions/chat-del"))
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);

    assert!(sup_del
        .list_sessions(&project_id, "chat-del")
        .await
        .is_empty());
    assert_eq!(
        sup_keep.list_sessions(&project_id, "chat-keep").await.len(),
        1
    );

    let sup_del_recreated = hub.browsers.get_or_create(
        &project_id,
        "chat-del",
        "gpt",
        mock_browser_config(
            &usage_dir,
            &project_id,
            "chat-del",
            "gpt",
            &hub.failed_usage_writes,
        ),
    );
    assert!(!Arc::ptr_eq(&sup_del, &sup_del_recreated));

    hub.shutdown().await;
}

#[tokio::test]
async fn skill_preview_accepts_payload_exceeding_default_2mb_limit() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn demo() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots);

    let padding = "a".repeat(200 * 1024);
    let files: Vec<Value> = (0..12)
        .map(|idx| {
            json!({
                "filename": format!("skill-{idx}.md"),
                "content": format!("---\nname: skill-{idx}\ndescription: Large skill {idx}\n---\n{padding}")
            })
        })
        .collect();

    let payload = json!({ "files": files });
    let encoded = serde_json::to_vec(&payload).unwrap();
    assert!(encoded.len() > 2 * 1024 * 1024);

    let resp = app
        .clone()
        .oneshot(json_req("POST", "/api/extensions/skills/preview", payload))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let previews = body["files"].as_array().unwrap();
    assert_eq!(previews.len(), 12);
    assert!(previews.iter().all(|item| item.get("error").is_none()));

    hub.shutdown().await;
}

#[tokio::test]
async fn record_learning_session_gates_on_settings_before_recording() {
    let temp = tempfile::tempdir().unwrap();
    let sessions_dir = temp.path().join("sessions");
    let learning_dir = temp.path().join("learning");
    let store = SessionStore::open_with_mode(&sessions_dir, StoreMode::Json).unwrap();
    let learning = Arc::new(LearningRuntime::new(learning_dir.clone()));

    store
        .upsert(UpsertInput {
            id: "chat-learn".to_owned(),
            title: Some("Learn".to_owned()),
            messages: vec![
                json!({ "id": "u1", "role": "user", "parts": [{ "type": "text", "text": "hello" }] }),
                json!({ "id": "a1", "role": "assistant", "parts": [{ "type": "text", "text": "world" }] }),
            ],
            ..Default::default()
        })
        .await
        .unwrap();

    learning
        .update_settings(&json!({ "enabled": true, "history": true, "historyCapture": false }))
        .unwrap();
    record_learning_session(&store, &learning, "chat-learn", &[]).await;

    let events = EventStore::new(learning_dir.clone());
    assert!(events.read_events().unwrap().is_empty());

    learning
        .update_settings(&json!({ "enabled": true, "history": true, "historyCapture": true }))
        .unwrap();
    record_learning_session(&store, &learning, "chat-learn", &[]).await;

    assert!(!events.read_events().unwrap().is_empty());
}

#[tokio::test]
async fn project_context_does_not_cache_startup_judge_provider() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn demo() {}\n").unwrap();
    fs::write(
        home.join("model-settings.json"),
        serde_json::to_vec(&json!({
            "judge": { "key": "demo:demo-agent" }
        }))
        .unwrap(),
    )
    .unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, _app) = build_test_hub(&home, &roots);
    let project_id = hub.resolve_project_id(None).await.unwrap();
    let ctx = hub.project(&project_id).await.unwrap();

    assert!(ctx.learning.judge_provider().is_none());

    hub.shutdown().await;
}

fn mark_job_completed(learning_dir: &Path, job_id: &str) {
    let pending_path = learning_dir
        .join("jobs/pending")
        .join(format!("{job_id}.json"));
    let completed_dir = learning_dir.join("jobs/completed");
    fs::create_dir_all(&completed_dir).unwrap();

    let mut job: Value = serde_json::from_slice(&fs::read(&pending_path).unwrap()).unwrap();
    job["status"] = json!("completed");
    fs::write(
        completed_dir.join(format!("{job_id}.json")),
        serde_json::to_vec(&job).unwrap(),
    )
    .unwrap();
    fs::remove_file(&pending_path).unwrap();
}

#[tokio::test]
async fn dreaming_apply_and_undo_enqueue_portable_sync_when_enabled() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn demo() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots);
    let project_id = hub.resolve_project_id(None).await.unwrap();
    let ctx = hub.project(&project_id).await.unwrap();

    if let Some(worker) = &ctx.learning_worker {
        worker.shutdown().await;
    }

    ctx.learning
        .update_settings(&json!({ "enabled": true, "knowledge": true, "portable": true }))
        .unwrap();
    ctx.learning
        .record_session_with_parent(
            "chat-dream",
            &[
                json!({ "id": "u1", "role": "user", "parts": [{ "type": "text", "text": "how does auth work?" }] }),
                json!({ "id": "a1", "role": "assistant", "parts": [{ "type": "text", "text": "via tokens" }] }),
            ],
            &[],
            None,
        )
        .unwrap();

    let (interaction_id, revision) = ctx
        .knowledge
        .store()
        .interaction_revisions()
        .unwrap()
        .into_iter()
        .next()
        .expect("recorded interaction revision");

    let before: KnowledgeArtifact = serde_json::from_value(json!({
        "id": "k-dream-1",
        "title": "Auth flow",
        "category": "flows",
        "confidence": "high",
        "status": "active",
        "verification": "user",
        "source_interactions": [interaction_id],
        "source_revision": revision,
        "body": "Original summary"
    }))
    .unwrap();
    let mut after = before.clone();
    after.body = "Refined summary".to_owned();

    let saved_before = ctx.knowledge.store().save(&before).unwrap();
    let mut saved_after = saved_before.clone();
    saved_after.body = after.body.clone();
    let report = DreamingReport {
        schema_version: 1,
        id: "dream-sync-1".to_owned(),
        created_at: "2027-01-01T00:00:00Z".to_owned(),
        summary: "Refine auth flow".to_owned(),
        inputs: None,
        considered: 1,
        omitted: 0,
        changes: vec![DreamingChange {
            before: saved_before,
            after: saved_after,
            reason: "clarity".to_owned(),
        }],
        status: DreamingStatus::Proposed,
        decisions: Vec::new(),
        in_effect: None,
    };
    ctx.knowledge.dreaming().save(&report).unwrap();

    let apply_resp = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/learning/dreaming/dream-sync-1",
            json!({ "action": "apply" }),
        ))
        .await
        .unwrap();
    assert_eq!(apply_resp.status(), StatusCode::OK);

    let pending_after_apply = ctx.learning.queue.list(JobStatus::Pending).unwrap();
    let sync_job = pending_after_apply
        .iter()
        .find(|job| job.kind == JobKind::SyncPortable && job.interaction_id == "portable-sync")
        .expect("SyncPortable queued after apply");
    mark_job_completed(&ctx.learning_dir, &sync_job.job_id);

    let undo_resp = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/learning/dreaming/dream-sync-1",
            json!({ "action": "undo" }),
        ))
        .await
        .unwrap();
    assert_eq!(undo_resp.status(), StatusCode::OK);

    let pending_after_undo = ctx.learning.queue.list(JobStatus::Pending).unwrap();
    let undo_job = pending_after_undo
        .iter()
        .find(|job| job.kind == JobKind::SyncPortable && job.interaction_id == "portable-sync")
        .expect("SyncPortable requeued after undo");
    mark_job_completed(&ctx.learning_dir, &undo_job.job_id);

    let dismiss_report = DreamingReport {
        id: "dream-sync-2".to_owned(),
        ..report
    };
    ctx.knowledge.dreaming().save(&dismiss_report).unwrap();

    let dismiss_resp = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/learning/dreaming/dream-sync-2",
            json!({ "action": "dismiss" }),
        ))
        .await
        .unwrap();
    assert_eq!(dismiss_resp.status(), StatusCode::OK);

    let pending_after_dismiss = ctx.learning.queue.list(JobStatus::Pending).unwrap();
    assert!(pending_after_dismiss
        .iter()
        .all(|job| job.kind != JobKind::SyncPortable));

    hub.shutdown().await;
}

#[tokio::test]
async fn add_mcp_extension_rejects_retired_sse_transports() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("lib.rs"), "pub fn demo() {}\n").unwrap();

    let roots = format!("repo\t{}", repo.display());
    let (hub, app) = build_test_hub(&home, &roots);

    for transport in ["sse", "server-sent-events"] {
        let resp = app
            .clone()
            .oneshot(json_req(
                "POST",
                "/api/extensions",
                json!({
                    "scope": "global",
                    "kind": "mcp",
                    "name": "legacy-mcp",
                    "config": {
                        "type": transport,
                        "url": "https://example.com/mcp"
                    }
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        let bytes = to_bytes(resp.into_body(), 16 * 1024).await.unwrap();
        let body = String::from_utf8_lossy(&bytes);
        assert!(body.contains("http"), "unexpected message: {body}");
    }

    assert!(!home.join("mcp.json").exists());

    let ok_resp = app
        .clone()
        .oneshot(json_req(
            "POST",
            "/api/extensions",
            json!({
                "scope": "global",
                "kind": "mcp",
                "name": "modern-mcp",
                "config": {
                    "type": "http",
                    "url": "https://example.com/mcp"
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::CREATED);

    hub.shutdown().await;
}
