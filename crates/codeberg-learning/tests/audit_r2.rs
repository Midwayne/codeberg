//! Regression tests for Round-2 audit polish items in `codeberg-learning`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use codeberg_learning::knowledge::{
    capture_repositories, capture_source_commits, redact_text, with_user_notes,
    CodebaseStudyResult, CodebaseStudyRunner, CodebaseStudyState, DreamingDecision,
    KnowledgeArtifact, KnowledgeCategory, KnowledgeConfidence, KnowledgeEngine, KnowledgeStatus,
    SourceRef, UserConfirmedNote,
};
use codeberg_learning::learning::redact::redact_str;
use codeberg_learning::learning::{
    DatasetBucket, EnqueueOptions, EvaluationConfiguration, EvaluationModel, EvaluationTask,
    FeedbackSubmission, FnModelResolver, JobKind, JobStatus, LearningRuntime, LearningWorker,
    LearningWorkerConfig, Provenance, RepositoryVersion, WorkerModel,
};
use codeberg_learning::{write_settings, KnowledgeController, LearningError, LearningSettings};
use codeberg_llm::{
    ContentBlock, FinishReason, LlmError, LlmProvider, ModelEventStream, ModelRequest,
    ModelResponse, ModelTarget, TokenUsage,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("git command failed");
    assert!(status.success(), "git {args:?} failed");
}

fn init_temp_git_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init"]);
    git(dir.path(), &["config", "user.email", "test@codeberg.local"]);
    git(dir.path(), &["config", "user.name", "Codeberg Test"]);
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/auth.rs"),
        "pub fn rotate_token() -> &'static str { \"ok\" }\n",
    )
    .unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-m", "init"]);
    dir
}

struct CaptureProvider {
    response: String,
    prompts: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LlmProvider for CaptureProvider {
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
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        let joined = req
            .messages
            .iter()
            .flat_map(|m| m.content.iter())
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.prompts.lock().unwrap().push(joined);

        Ok(ModelResponse {
            content: vec![ContentBlock::Text {
                text: self.response.clone(),
            }],
            finish_reason: FinishReason::Stop,
            usage: Some(TokenUsage::default()),
        })
    }
}

struct DummyStudyRunner {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl CodebaseStudyRunner for DummyStudyRunner {
    async fn study(
        &self,
        _budget_tokens: u32,
        _cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(CodebaseStudyResult {
            notes: "Studied codebase.".into(),
            files: vec!["src/auth.rs".into()],
            output_tokens: 42,
            model: Some("openai:gpt-5".into()),
        })
    }
}

async fn wait_until<F>(mut predicate: F)
where
    F: FnMut() -> bool,
{
    for _ in 0..120 {
        if predicate() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    panic!("timed out waiting for worker condition");
}

#[tokio::test]
async fn batch_evaluation_job_with_evaluation_task_id_executes_and_writes_matching_report() {
    let dir = TempDir::new().unwrap();
    let repo = init_temp_git_repo();
    let root = dir.path().join("learning");

    let settings = LearningSettings {
        enabled: true,
        datasets: true,
        evals: true,
        ..Default::default()
    };
    write_settings(&root, &settings).unwrap();

    let runtime = Arc::new(LearningRuntime::new(root.clone()).with_env_enabled(true));
    let knowledge = Arc::new(KnowledgeEngine::new(
        root.clone(),
        vec![repo.path().to_path_buf()],
        None,
    ));

    let repos = vec![RepositoryVersion {
        path: repo
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        branch: Some("main".into()),
        commit: Some("abc123".into()),
    }];

    let messages = vec![
        json!({ "id": "u1", "role": "user", "parts": [{ "type": "text", "text": "Which function rotates tokens?" }] }),
        json!({ "id": "a1", "role": "assistant", "parts": [{ "type": "text", "text": "rotate_token" }] }),
    ];
    runtime
        .record_session("conv-eval-1", &messages, &repos)
        .unwrap();
    runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "conv-eval-1".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: Some("correct".into()),
        })
        .unwrap();

    let interaction_id = runtime
        .events
        .read_events()
        .unwrap()
        .into_iter()
        .find_map(|ev| match ev {
            codeberg_learning::learning::LearningEvent::AttemptRecorded { attempt, .. } => {
                Some(attempt.interaction_id)
            }
            _ => None,
        })
        .unwrap();

    let candidates = runtime.datasets.extract(&interaction_id, None).unwrap();
    assert!(!candidates.is_empty());
    let promoted = runtime
        .datasets
        .promote(
            &candidates[0].id,
            DatasetBucket::Eval,
            Provenance::UserConfirmed,
            Some(json!({ "files": ["src/auth.rs"], "expected": "rotate_token" })),
        )
        .unwrap();

    let config = EvaluationConfiguration {
        candidate: EvaluationModel {
            key: "openai:gpt-5".into(),
            model: "openai:gpt-5".into(),
            effort: "default".into(),
            context_window: 128_000,
        },
        judge: None,
    };

    let task_id = codeberg_learning::learning::stable_id(
        "evaluation",
        &[
            "read-only-rag-v1",
            &serde_json::to_string(&promoted).unwrap(),
            &serde_json::to_string(&config).unwrap(),
            &serde_json::to_string(&repos).unwrap(),
        ],
    );

    let task = EvaluationTask {
        id: task_id.clone(),
        harness_version: 1,
        example_id: promoted.id.clone(),
        source_revision: promoted.source_revision.clone(),
        configuration: config.clone(),
        repositories: repos.clone(),
    };
    runtime.evals.save_task(&task).unwrap();
    assert_eq!(runtime.evals.read_task(&task_id).unwrap(), Some(task));

    runtime
        .queue
        .enqueue(
            JobKind::EvaluateOutput,
            &task_id,
            EnqueueOptions {
                requeue_completed: true,
                source_refresh: false,
            },
        )
        .unwrap();

    let prompts = Arc::new(Mutex::new(Vec::new()));
    let provider: Arc<dyn LlmProvider> = Arc::new(CaptureProvider {
        response: "rotate_token".into(),
        prompts,
    });
    let resolver = Arc::new(FnModelResolver::new(
        move || {
            Some(WorkerModel {
                provider: Arc::clone(&provider),
                target: ModelTarget::new("openai", "gpt-5"),
            })
        },
        || None,
    ));

    let worker = LearningWorker::start(
        Arc::clone(&runtime),
        knowledge,
        resolver,
        vec![repo.path().to_path_buf()],
        LearningWorkerConfig {
            tick_interval: Duration::from_millis(20),
            watch_interval: Duration::from_secs(60),
        },
    );
    worker.wake();

    wait_until(|| runtime.evals.read_report(&task_id).unwrap().is_some()).await;
    worker.shutdown().await;

    let report = runtime.evals.read_report(&task_id).unwrap().unwrap();
    assert_eq!(report.id, task_id);
    assert_eq!(report.status, "completed");
    assert_eq!(report.configuration, config);
    assert_eq!(report.repositories, repos);
}

#[tokio::test]
async fn knowledge_engine_forwards_learning_model_check_to_codebase_study_service() {
    let dir = TempDir::new().unwrap();
    let repo = init_temp_git_repo();
    let root = dir.path().join("learning");

    let settings = LearningSettings {
        enabled: true,
        codebase_learnings: true,
        ..Default::default()
    };
    write_settings(&root, &settings).unwrap();

    let configured = Arc::new(AtomicBool::new(false));
    let runner_calls = Arc::new(AtomicUsize::new(0));
    let runner: Arc<dyn CodebaseStudyRunner> = Arc::new(DummyStudyRunner {
        calls: Arc::clone(&runner_calls),
    });

    let configured_flag = Arc::clone(&configured);
    let engine = KnowledgeEngine::new(root.clone(), vec![repo.path().to_path_buf()], Some(runner))
        .with_learning_model_check(Arc::new(move || configured_flag.load(Ordering::SeqCst)));

    let status_before = engine.codebase_status().await.unwrap();
    assert_eq!(status_before["available"], json!(false));

    let err = engine.trigger_codebase_study().await.unwrap_err();
    assert!(matches!(err, LearningError::Conflict(msg) if msg.contains("configured model")));
    assert_eq!(runner_calls.load(Ordering::SeqCst), 0);

    configured.store(true, Ordering::SeqCst);
    let status_after = engine.codebase_status().await.unwrap();
    assert_eq!(status_after["available"], json!(true));

    let completed = engine
        .study()
        .run_study(CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(completed.record.status, CodebaseStudyState::Ready);
    assert_eq!(runner_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn llm_cancelled_error_maps_to_learning_cancelled() {
    let mapped: LearningError = LlmError::Cancelled.into();
    assert!(matches!(mapped, LearningError::Cancelled));
    assert_eq!(mapped.code(), "cancelled");

    let other: LearningError = LlmError::Configuration("bad config".into()).into();
    assert!(matches!(
        other,
        LearningError::Llm(LlmError::Configuration(_))
    ));
}

#[tokio::test]
async fn worker_dreaming_preserves_user_confirmed_notes_and_applies_without_conflict() {
    let dir = TempDir::new().unwrap();
    let repo = init_temp_git_repo();
    let root = dir.path().join("learning");

    let settings = LearningSettings {
        enabled: true,
        knowledge: true,
        dreaming: true,
        ..Default::default()
    };
    write_settings(&root, &settings).unwrap();

    // Write a matching interaction event so freshness revision parity holds.
    let events_dir = root.join("events");
    fs::create_dir_all(&events_dir).unwrap();
    fs::write(
        events_dir.join("2027-01-01.jsonl"),
        format!(
            "{}\n{}\n",
            json!({ "type": "attempt_recorded", "attempt": { "attempt_id": "att-1", "interaction_id": "int-1" } }),
            json!({ "type": "feedback_recorded", "feedback": { "feedback_id": "fb-1", "attempt_id": "att-1" } }),
        ),
    )
    .unwrap();
    let rev = hex::encode(Sha256::digest(
        json!({ "attempts": ["att-1"], "feedback": ["fb-1"] })
            .to_string()
            .as_bytes(),
    ));

    let repos = capture_repositories(&[repo.path().to_path_buf()]).await;
    let commits: BTreeMap<String, String> = capture_source_commits(&repos);
    let repo_name = repos[0].path.clone();

    let notes = vec![UserConfirmedNote {
        interaction_id: "int-1".into(),
        source_revision: rev.clone(),
        text: "Always keep 24h TTL on staging.".into(),
        confirmed_at: "2027-01-01T11:00:00Z".into(),
        provenance: "user_confirmed".into(),
    }];
    let body = with_user_notes("Original rotation body.", Some(&notes));

    let artifact = KnowledgeArtifact {
        id: "know-annotated-1".into(),
        title: "Auth Rotation".into(),
        category: KnowledgeCategory::Services,
        slug: "auth-rotation".into(),
        created_at: "2027-01-01T10:00:00Z".into(),
        updated_at: "2027-01-01T10:00:00Z".into(),
        last_verified_at: "2027-01-01T10:00:00Z".into(),
        repositories: vec![repo_name.clone()],
        source_interactions: vec!["int-1".into()],
        historical_source_interactions: Vec::new(),
        source_revision: Some(rev.clone()),
        source_revisions: Some(HashMap::from([("int-1".into(), rev)])),
        source_commits: commits,
        source_refs: Some(vec![SourceRef {
            repo: repo_name,
            path: "src/auth.rs".into(),
            symbol: Some("rotate_token".into()),
        }]),
        source_hashes: None,
        claims: None,
        related_ids: Vec::new(),
        merged_into: None,
        verification: None,
        user_confirmed_notes: Some(notes.clone()),
        confidence: KnowledgeConfidence::High,
        status: KnowledgeStatus::Active,
        body,
        extra: Default::default(),
    };

    let runtime = Arc::new(LearningRuntime::new(root.clone()).with_env_enabled(true));
    let knowledge = Arc::new(KnowledgeEngine::new(
        root.clone(),
        vec![repo.path().to_path_buf()],
        None,
    ));
    knowledge.store().save(&artifact).unwrap();

    runtime
        .queue
        .enqueue(
            JobKind::ConsolidateKnowledge,
            "dream-annotated-1",
            EnqueueOptions {
                requeue_completed: true,
                source_refresh: false,
            },
        )
        .unwrap();

    let prompts = Arc::new(Mutex::new(Vec::new()));
    let provider: Arc<dyn LlmProvider> = Arc::new(CaptureProvider {
        response: json!({
            "summary": "Tighten rotation wording",
            "changes": [{
                "id": "know-annotated-1",
                "title": "Auth Token Rotation",
                "body": "Tightened rotation body.",
                "status": "active",
                "reason": "Clearer phrasing"
            }]
        })
        .to_string(),
        prompts: Arc::clone(&prompts),
    });

    let resolver = Arc::new(FnModelResolver::new(
        move || {
            Some(WorkerModel {
                provider: Arc::clone(&provider),
                target: ModelTarget::new("openai", "gpt-5"),
            })
        },
        || None,
    ));

    let worker = LearningWorker::start(
        Arc::clone(&runtime),
        Arc::clone(&knowledge),
        resolver,
        vec![repo.path().to_path_buf()],
        LearningWorkerConfig {
            tick_interval: Duration::from_millis(20),
            watch_interval: Duration::from_secs(60),
        },
    );
    worker.wake();

    wait_until(|| !knowledge.dreaming().list().unwrap().is_empty()).await;
    worker.shutdown().await;

    // LLM prompt should strip user-confirmed notes from body.
    let prompt_text = prompts.lock().unwrap().join("\n");
    assert!(!prompt_text.contains("Always keep 24h TTL on staging."));

    let reports = knowledge.dreaming().list().unwrap();
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.changes.len(), 1);
    assert_eq!(report.changes[0].after.user_confirmed_notes, Some(notes));
    assert!(report.changes[0]
        .after
        .body
        .contains("Always keep 24h TTL on staging."));

    // Applying the report must succeed without 409 conflict!
    let applied = knowledge
        .dreaming()
        .decide(
            &report.id,
            DreamingDecision::Apply,
            knowledge.store(),
            &repos,
            &settings,
        )
        .await
        .unwrap();
    assert_eq!(applied.in_effect, Some(true));
}

#[test]
fn earliest_header_and_prefix_redaction_cover_both_knowledge_and_learning() {
    let prefix_line = "api_key=sk-1234567890abcdef Authorization: Bearer secret";
    let k1 = redact_text(prefix_line);
    assert!(
        !k1.contains("sk-1234567890abcdef"),
        "knowledge leaked prefix key: {k1}"
    );
    assert!(
        !k1.contains("secret"),
        "knowledge leaked header secret: {k1}"
    );

    let l1 = redact_str(prefix_line);
    assert!(
        !l1.contains("sk-1234567890abcdef"),
        "learning leaked prefix key: {l1}"
    );
    assert!(
        !l1.contains("secret"),
        "learning leaked header secret: {l1}"
    );

    let multi_header = "set-cookie: session=rawsecret123, authorization: other";
    let k2 = redact_text(multi_header);
    assert!(
        !k2.contains("rawsecret123"),
        "knowledge leaked earlier set-cookie: {k2}"
    );
    assert!(
        !k2.contains("other"),
        "knowledge leaked later authorization: {k2}"
    );

    let l2 = redact_str(multi_header);
    assert!(
        !l2.contains("rawsecret123"),
        "learning leaked earlier set-cookie: {l2}"
    );
    assert!(
        !l2.contains("other"),
        "learning leaked later authorization: {l2}"
    );
}

#[test]
fn update_settings_enqueues_sync_portable_when_portable_inputs_change() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("learning");
    let runtime = LearningRuntime::new(root);

    // Turning portable on enqueues SyncPortable.
    runtime
        .update_settings(&json!({ "enabled": true, "portable": true }))
        .unwrap();
    let jobs = runtime.queue.list(JobStatus::Pending).unwrap();
    assert!(jobs
        .iter()
        .any(|j| j.kind == JobKind::SyncPortable && j.interaction_id == "portable-sync"));

    // Simulate job completion, then change a portable input (`categories.flows`).
    let job = jobs
        .into_iter()
        .find(|j| j.kind == JobKind::SyncPortable)
        .unwrap();
    let now = Utc::now();
    let claimed = runtime
        .queue
        .claim(Some(JobKind::SyncPortable), false, now)
        .unwrap()
        .unwrap();
    assert_eq!(claimed.job_id, job.job_id);
    runtime.queue.complete(&claimed, now).unwrap();

    runtime
        .update_settings(&json!({ "categories": { "flows": false } }))
        .unwrap();
    let requeued = runtime.queue.list(JobStatus::Pending).unwrap();
    assert!(requeued
        .iter()
        .any(|j| j.kind == JobKind::SyncPortable && j.interaction_id == "portable-sync"));
}

#[tokio::test]
async fn worker_knowledge_prioritizes_evidence_used_repo_and_symbol_over_files_inspected() {
    let dir = TempDir::new().unwrap();
    let repo = init_temp_git_repo();
    let root = dir.path().join("learning");

    let settings = LearningSettings {
        enabled: true,
        knowledge: true,
        knowledge_capture: true,
        ..Default::default()
    };
    write_settings(&root, &settings).unwrap();

    let runtime = Arc::new(LearningRuntime::new(root.clone()).with_env_enabled(true));
    let knowledge = Arc::new(KnowledgeEngine::new(
        root.clone(),
        vec![repo.path().to_path_buf()],
        None,
    ));

    let repo_name = repo
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let repos = vec![RepositoryVersion {
        path: repo_name.clone(),
        branch: Some("main".into()),
        commit: None,
    }];

    // Include BOTH files_inspected (via tool output) and evidence_used (with symbol) for src/auth.rs.
    let messages = vec![
        json!({ "id": "u1", "role": "user", "parts": [{ "type": "text", "text": "Explain rotate_token" }] }),
        json!({
            "id": "a1",
            "role": "assistant",
            "parts": [
                {
                    "type": "tool-read_file",
                    "toolCallId": "tc-1",
                    "state": "output-available",
                    "input": { "path": "src/auth.rs" },
                    "output": { "path": "src/auth.rs", "content": "pub fn rotate_token() -> &'static str { \"ok\" }" }
                },
                {
                    "type": "tool-find_symbol",
                    "toolCallId": "tc-2",
                    "state": "output-available",
                    "input": { "name": "rotate_token" },
                    "output": {
                        "hits": [{
                            "repo": repo_name,
                            "path": "src/auth.rs",
                            "symbol": "rotate_token",
                            "content": "pub fn rotate_token() -> &'static str { \"ok\" }"
                        }]
                    }
                },
                { "type": "text", "text": "rotate_token returns ok." }
            ]
        }),
    ];
    runtime
        .record_session("conv-ev-1", &messages, &repos)
        .unwrap();
    runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "conv-ev-1".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: None,
        })
        .unwrap();

    let prompts = Arc::new(Mutex::new(Vec::new()));
    let provider: Arc<dyn LlmProvider> = Arc::new(CaptureProvider {
        response: json!({ "action": "skip", "reason": "test observation capture" }).to_string(),
        prompts: Arc::clone(&prompts),
    });
    let resolver = Arc::new(FnModelResolver::new(
        move || {
            Some(WorkerModel {
                provider: Arc::clone(&provider),
                target: ModelTarget::new("openai", "gpt-5"),
            })
        },
        || None,
    ));

    let worker = LearningWorker::start(
        Arc::clone(&runtime),
        knowledge,
        resolver,
        vec![repo.path().to_path_buf()],
        LearningWorkerConfig {
            tick_interval: Duration::from_millis(20),
            watch_interval: Duration::from_secs(60),
        },
    );
    worker.wake();

    wait_until(|| !prompts.lock().unwrap().is_empty()).await;
    worker.shutdown().await;

    let prompt_text = prompts.lock().unwrap().join("\n");
    assert!(
        prompt_text.contains("\"symbol\":\"rotate_token\""),
        "evidence_used symbol must be preserved even when files_inspected lists the same path: {prompt_text}"
    );
}

#[tokio::test]
async fn codebase_study_recovers_with_default_record_on_corrupt_json_and_preserves_symlink_error() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("learning");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("codebase-learnings.json"), "{not-valid-json").unwrap();

    let engine = KnowledgeEngine::new(root.clone(), Vec::new(), None);
    let status = engine.study().status().await.unwrap();
    assert_eq!(status.record.status, CodebaseStudyState::Idle);
    assert!(status.record.notes.is_none());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = TempDir::new().unwrap();
        let target = outside.path().join("secret.json");
        fs::write(&target, "{}").unwrap();
        fs::remove_file(root.join("codebase-learnings.json")).unwrap();
        symlink(&target, root.join("codebase-learnings.json")).unwrap();

        let err = engine.study().status().await.unwrap_err();
        assert!(matches!(err, LearningError::InvalidInput(_)));
    }
}
