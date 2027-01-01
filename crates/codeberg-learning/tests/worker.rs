//! End-to-end integration tests for the background `LearningWorker`.

use std::collections::HashMap;
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use codeberg_learning::knowledge::{
    capture_repositories, capture_source_commits, KnowledgeArtifact, KnowledgeCategory,
    KnowledgeConfidence, KnowledgeEngine, KnowledgeStatus, SourceRef,
};
use codeberg_learning::learning::{
    DatasetBucket, EnqueueOptions, FeedbackSubmission, FnModelResolver, JobKind, JobStatus,
    LearningRuntime, LearningWorker, LearningWorkerConfig, RepositoryVersion, WorkerModel,
};
use codeberg_learning::{write_settings, KnowledgeController, LearningSettings};
use codeberg_llm::{
    ContentBlock, FinishReason, LlmError, LlmProvider, ModelEventStream, ModelRequest,
    ModelResponse, ModelTarget, TokenUsage,
};
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

struct RoutingMockProvider {
    repo_name: String,
    calls: Arc<AtomicUsize>,
    gate: Option<(Arc<Notify>, Arc<Notify>)>,
}

#[async_trait]
impl LlmProvider for RoutingMockProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        Err(LlmError::Cancelled)
    }

    async fn generate(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);

        if let Some((entered, release)) = &self.gate {
            entered.notify_waiters();
            tokio::select! {
                _ = cancel.cancelled() => return Err(LlmError::Cancelled),
                _ = release.notified() => {}
            }
        }

        let sys = req.system.first().map(|b| b.text.as_str()).unwrap_or("");

        let reply = if sys.contains("working-style preferences") {
            json!({
                "add": [{
                    "kind": "preference",
                    "statement": "Prefers direct file paths with concise explanations",
                    "evidence": "Always cite file paths directly"
                }]
            })
            .to_string()
        } else if sys.contains("consolidate verified codebase Knowledge") {
            json!({
                "summary": "Tighten auth summary",
                "changes": [{
                    "id": "know-dream-1",
                    "title": "Refined Auth Rotation",
                    "body": "Refined rotation summary.",
                    "status": "active",
                    "reason": "Clearer wording"
                }]
            })
            .to_string()
        } else if sys.contains("portable memory entry") {
            json!({
                "kind": "api",
                "title": "Auth Token Rotation",
                "summary": "rotate_token refreshes sessions in src/auth.rs",
                "facts": ["Calls rotate_token() in src/auth.rs"],
                "caveats": []
            })
            .to_string()
        } else if req.target.model == "judge" {
            json!({ "choice": "all", "rationale": "Exact match" }).to_string()
        } else if !sys.is_empty() {
            // Knowledge extraction response.
            json!({
                "action": "upsert",
                "reason": "Grounded auth rotation behavior",
                "category": "services",
                "slug": "auth-rotation",
                "title": "Auth token rotation",
                "confidence": "high",
                "status": "active",
                "claims": [{
                    "statement": "rotate_token issues a fresh token",
                    "evidence": [{
                        "repo": self.repo_name,
                        "path": "src/auth.rs",
                        "symbol": "rotate_token",
                        "quote": "pub fn rotate_token() -> &'static str"
                    }]
                }]
            })
            .to_string()
        } else {
            // Eval candidate generation.
            "rotate_token".to_owned()
        };

        Ok(ModelResponse {
            content: vec![ContentBlock::Text { text: reply }],
            finish_reason: FinishReason::Stop,
            usage: Some(TokenUsage {
                input_tokens: 10,
                output_tokens: 20,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                reasoning_tokens: 0,
            }),
        })
    }
}

fn init_git_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success());
    };
    run(&["init"]);
    run(&["config", "user.email", "worker@codeberg.local"]);
    run(&["config", "user.name", "Worker Test"]);
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/auth.rs"),
        "pub fn rotate_token() -> &'static str { \"fresh\" }\n",
    )
    .unwrap();
    run(&["add", "."]);
    run(&["commit", "-m", "init"]);
    dir
}

fn sample_messages(repo_name: &str) -> Vec<serde_json::Value> {
    vec![
        json!({
            "id": "u1",
            "role": "user",
            "parts": [{ "type": "text", "text": "How does auth token rotation work?" }]
        }),
        json!({
            "id": "a1",
            "role": "assistant",
            "parts": [
                {
                    "type": "tool-search_code",
                    "toolCallId": "tc1",
                    "input": { "query": "rotate_token" },
                    "output": {
                        "results": [{
                            "repo": repo_name,
                            "path": "src/auth.rs",
                            "symbol": "rotate_token",
                            "snippet": "pub fn rotate_token() -> &'static str"
                        }]
                    }
                },
                { "type": "text", "text": "src/auth.rs defines rotate_token." }
            ]
        }),
    ]
}

#[tokio::test]
async fn worker_claims_and_executes_feedback_dreaming_portable_and_eval_jobs_end_to_end() {
    let git_repo = init_git_repo();
    let root = TempDir::new().unwrap();
    let repo_name = git_repo
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let project_roots = vec![git_repo.path().to_path_buf()];

    let settings = LearningSettings {
        enabled: true,
        portable: true,
        portable_notes: true,
        dreaming: true,
        ..LearningSettings::default()
    };
    write_settings(root.path(), &settings).unwrap();

    let knowledge = Arc::new(KnowledgeEngine::new(
        root.path(),
        project_roots.clone(),
        None,
    ));
    let runtime = Arc::new(
        LearningRuntime::new(root.path().to_path_buf())
            .with_env_enabled(true)
            .with_knowledge_controller(knowledge.clone()),
    );

    // Record a session + positive feedback with reason -> queues Dataset, Profile, and Knowledge jobs!
    let repos = capture_repositories(&project_roots).await;
    let commits = capture_source_commits(&repos);
    let learning_repos: Vec<RepositoryVersion> = repos
        .iter()
        .map(|r| RepositoryVersion {
            path: r.path.clone(),
            branch: r.branch.clone(),
            commit: r.commit.clone(),
        })
        .collect();
    runtime
        .record_session("chat-worker", &sample_messages(&repo_name), &learning_repos)
        .unwrap();
    runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "chat-worker".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: Some("Always cite file paths directly".into()),
        })
        .unwrap();

    // Also add one existing verified artifact and queue a dreaming consolidation job!
    let revisions = knowledge.store().interaction_revisions().unwrap();
    let (int_id, rev) = revisions.iter().next().unwrap();
    knowledge
        .store()
        .save(&KnowledgeArtifact {
            id: "know-dream-1".into(),
            title: "Original Auth Rotation".into(),
            category: KnowledgeCategory::Services,
            slug: "orig-auth".into(),
            created_at: "2027-01-01T10:00:00Z".into(),
            updated_at: "2027-01-01T10:00:00Z".into(),
            last_verified_at: "2027-01-01T10:00:00Z".into(),
            repositories: vec![repo_name.clone()],
            source_interactions: vec![int_id.clone()],
            historical_source_interactions: Vec::new(),
            source_revision: Some(rev.clone()),
            source_revisions: Some(HashMap::from([(int_id.clone(), rev.clone())])),
            source_commits: commits,
            source_refs: Some(vec![SourceRef {
                repo: repo_name.clone(),
                path: "src/auth.rs".into(),
                symbol: Some("rotate_token".into()),
            }]),
            source_hashes: None,
            claims: None,
            related_ids: Vec::new(),
            merged_into: None,
            verification: None,
            user_confirmed_notes: None,
            confidence: KnowledgeConfidence::High,
            status: KnowledgeStatus::Active,
            body: "Original rotation body.".into(),
            extra: Default::default(),
        })
        .unwrap();
    knowledge.request_dreaming().await.unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let provider: Arc<dyn LlmProvider> = Arc::new(RoutingMockProvider {
        repo_name,
        calls: Arc::clone(&calls),
        gate: None,
    });
    let model = WorkerModel {
        provider: Arc::clone(&provider),
        target: ModelTarget::new("mock", "learning"),
    };
    let judge = WorkerModel {
        provider,
        target: ModelTarget::new("mock", "judge"),
    };
    let resolver = Arc::new(FnModelResolver::new(
        move || Some(model.clone()),
        move || Some(judge.clone()),
    ));

    let worker = LearningWorker::start(
        Arc::clone(&runtime),
        Arc::clone(&knowledge),
        resolver,
        project_roots,
        LearningWorkerConfig {
            tick_interval: Duration::from_millis(20),
            watch_interval: Duration::from_secs(60),
        },
    );

    // Wait for initial batch (Dataset + Knowledge + Profile + Dreaming + follow-up SyncPortable + RewritePortable).
    for _ in 0..80 {
        let counts = runtime.queue.counts().unwrap();
        if counts.pending == 0 && counts.processing == 0 && counts.completed >= 5 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let counts = runtime.queue.counts().unwrap();
    assert_eq!(counts.failed, 0, "no jobs should fail: {counts:?}");
    assert_eq!(counts.pending, 0);
    assert!(
        counts.completed >= 5,
        "expected >=5 completed jobs, got {counts:?}"
    );

    // Verify outputs of ExtractDataset, ExtractKnowledge, ExtractProfile, ConsolidateKnowledge, Sync/RewritePortable.
    let candidates = runtime.datasets.list(DatasetBucket::Candidates).unwrap();
    assert!(!candidates.is_empty());
    assert!(knowledge
        .store()
        .get(KnowledgeCategory::Services, "auth-rotation")
        .unwrap()
        .is_some());
    assert!(root.path().join("profile/notes.json").exists());
    assert!(!knowledge.dreaming().list().unwrap().is_empty());
    assert!(knowledge.portable().markdown_path().exists());
    assert!(!knowledge.portable().list_entries().unwrap().is_empty());

    // Promote a candidate to Eval -> automatically enqueues EvaluateOutput, worker runs it!
    let cand = &candidates[0];
    runtime
        .review_candidate(
            &cand.id,
            "eval",
            Some(json!({ "files": ["src/auth.rs"], "expected": "rotate_token" })),
        )
        .unwrap();
    worker.wake();

    for _ in 0..80 {
        if !runtime.evals.list_reports().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let reports = runtime.evals.list_reports().unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].status, "completed");

    worker.shutdown().await;
    assert!(!worker.is_processing());
    assert!(calls.load(Ordering::SeqCst) >= 4);
}

#[tokio::test]
async fn worker_exposes_live_processing_flag_and_respects_settings_gates() {
    let root = TempDir::new().unwrap();
    let settings = LearningSettings {
        enabled: true,
        knowledge: false,
        datasets: true,
        profile: true,
        ..LearningSettings::default()
    };
    write_settings(root.path(), &settings).unwrap();

    let knowledge = Arc::new(KnowledgeEngine::new(root.path(), Vec::new(), None));
    let runtime = Arc::new(
        LearningRuntime::new(root.path().to_path_buf())
            .with_env_enabled(true)
            .with_knowledge_controller(knowledge.clone()),
    );

    // Record feedback with reason so ExtractProfile has input; enqueue disabled ExtractKnowledge too.
    runtime
        .record_session(
            "chat-gate",
            &sample_messages("repo"),
            &[RepositoryVersion {
                path: "/repo".into(),
                branch: None,
                commit: None,
            }],
        )
        .unwrap();
    runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "chat-gate".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: Some("Keep it brief".into()),
        })
        .unwrap();
    runtime
        .queue
        .enqueue(
            JobKind::ExtractKnowledge,
            "int-disabled",
            EnqueueOptions::default(),
        )
        .unwrap();

    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let provider: Arc<dyn LlmProvider> = Arc::new(RoutingMockProvider {
        repo_name: "repo".into(),
        calls: Arc::new(AtomicUsize::new(0)),
        gate: Some((Arc::clone(&entered), Arc::clone(&release))),
    });
    let model = WorkerModel {
        provider,
        target: ModelTarget::new("mock", "learning"),
    };
    let resolver = Arc::new(FnModelResolver::new(move || Some(model.clone()), || None));

    let worker = LearningWorker::start(
        Arc::clone(&runtime),
        Arc::clone(&knowledge),
        resolver,
        Vec::new(),
        LearningWorkerConfig {
            tick_interval: Duration::from_millis(15),
            watch_interval: Duration::from_secs(60),
        },
    );

    // While ExtractProfile is blocked in provider.generate, is_processing() MUST be true!
    entered.notified().await;
    assert!(worker.is_processing());
    let snap = runtime
        .queue
        .status_snapshot_with_worker(None, worker.is_processing())
        .unwrap();
    assert_eq!(snap["working"], true);

    release.notify_waiters();

    for _ in 0..50 {
        if !worker.is_processing()
            && runtime
                .queue
                .list(JobStatus::Completed)
                .unwrap()
                .iter()
                .any(|j| j.kind == JobKind::ExtractProfile)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(!worker.is_processing());

    // Disabled ExtractKnowledge job stayed pending (never claimed!).
    let pending = runtime.queue.list(JobStatus::Pending).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, JobKind::ExtractKnowledge);

    worker.shutdown().await;
    let _ = AtomicBool::new(false);
}
