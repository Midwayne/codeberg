//! Regression tests for all confirmed Wave B3 Knowledge & Learning audit fixes.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{Duration as ChronoDuration, Utc};
use codeberg_learning::io::{read_jsonl_lines, resolve_contained_path, write_json_atomic};
use codeberg_learning::knowledge::{
    capture_repositories, capture_source_commits, check_commit_freshness,
    current_verified_artifacts, ensure_portable_active, projected_knowledge_artifacts, redact_json,
    redact_text, render_knowledge_body, search_knowledge, CodebaseStudyResult, CodebaseStudyRunner,
    CodebaseStudyService, CodebaseStudyState, DreamingChange, DreamingDecision, DreamingReport,
    DreamingStatus, DreamingStore, KnowledgeArtifact, KnowledgeCategory, KnowledgeConfidence,
    KnowledgeEngine, KnowledgeStatus, KnowledgeStore, PortableStore, SourceRef,
};
use codeberg_learning::learning::redact::redact_str;
use codeberg_learning::learning::{
    record_session_with_parent, redact_secrets, DatasetBucket, DurableJobQueue, EnqueueOptions,
    EventStore, FailureCategory, FeedbackSubmission, JobKind, JobStatus, LearningJob,
    LearningRuntime, RepositoryVersion,
};
use codeberg_learning::{
    read_settings, write_settings, KnowledgeController, LearningError, LearningSettings,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::sync::Notify;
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
    fs::write(dir.path().join("src/auth.rs"), "pub fn rotate() {}\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-m", "init"]);
    dir
}

fn write_matching_event(root: &Path, interaction_id: &str) -> String {
    let events_dir = root.join("events");
    fs::create_dir_all(&events_dir).unwrap();
    let att_id = format!("att-{interaction_id}");
    let fb_id = format!("fb-{interaction_id}");

    let lines = format!(
        "{}\n{}\n",
        json!({
            "type": "attempt_recorded",
            "attempt": { "attempt_id": att_id, "interaction_id": interaction_id }
        }),
        json!({
            "type": "feedback_recorded",
            "feedback": { "feedback_id": fb_id, "attempt_id": att_id }
        })
    );
    fs::write(events_dir.join("2027-01-01.jsonl"), lines).unwrap();

    let payload = json!({ "attempts": [att_id], "feedback": [fb_id] }).to_string();
    hex::encode(Sha256::digest(payload.as_bytes()))
}

fn base_artifact(
    id: &str,
    slug: &str,
    title: &str,
    repo_name: &str,
    rev: &str,
    commits: BTreeMap<String, String>,
) -> KnowledgeArtifact {
    KnowledgeArtifact {
        id: id.to_owned(),
        title: title.to_owned(),
        category: KnowledgeCategory::Services,
        slug: slug.to_owned(),
        created_at: "2027-01-01T10:00:00Z".into(),
        updated_at: "2027-01-01T10:00:00Z".into(),
        last_verified_at: "2027-01-01T10:00:00Z".into(),
        repositories: vec![repo_name.to_owned()],
        source_interactions: vec!["int-1".into()],
        historical_source_interactions: Vec::new(),
        source_revision: Some(rev.to_owned()),
        source_revisions: Some(HashMap::from([("int-1".into(), rev.to_owned())])),
        source_commits: commits,
        source_refs: Some(vec![SourceRef {
            repo: repo_name.to_owned(),
            path: "src/auth.rs".into(),
            symbol: Some("rotate".into()),
        }]),
        source_hashes: None,
        claims: None,
        related_ids: Vec::new(),
        merged_into: None,
        verification: None,
        user_confirmed_notes: None,
        confidence: KnowledgeConfidence::High,
        status: KnowledgeStatus::Active,
        body: "Original body about auth rotation.".into(),
        extra: Default::default(),
    }
}

#[test]
fn dreaming_job_uses_attempt_count_deduplicates_manual_and_deserializes_legacy() {
    let temp = TempDir::new().unwrap();
    let settings = LearningSettings::default();
    write_settings(temp.path(), &settings).unwrap();

    let dreaming = DreamingStore::new(temp.path());
    let first = dreaming.enqueue_request(&settings).unwrap();
    let second = dreaming.enqueue_request(&settings).unwrap();

    assert_eq!(first["job_id"], second["job_id"]);
    assert_eq!(first["attempt_count"], 0);
    assert!(first.get("attempts").is_none());

    let queue = DurableJobQueue::new(temp.path().to_path_buf());
    let pending = queue.list(JobStatus::Pending).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, JobKind::ConsolidateKnowledge);
    assert_eq!(pending[0].attempt_count, 0);

    // Legacy job file missing `attempt_count` still deserializes via #[serde(default)].
    let legacy_json = json!({
        "job_id": "job-legacy1",
        "type": "consolidate_knowledge",
        "interaction_id": "dream-legacy",
        "status": "pending",
        "attempts": 0,
        "created_at": "2027-01-01T00:00:00Z",
        "updated_at": "2027-01-01T00:00:00Z"
    });
    let parsed: LearningJob = serde_json::from_value(legacy_json).unwrap();
    assert_eq!(parsed.attempt_count, 0);
}

#[tokio::test]
async fn dreaming_projection_applies_to_recall_search_and_portable_pack() {
    let git_repo = init_temp_git_repo();
    let temp = TempDir::new().unwrap();
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();
    let rev = write_matching_event(temp.path(), "int-1");
    let repos = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits = capture_source_commits(&repos);

    let settings = LearningSettings {
        enabled: true,
        knowledge: true,
        portable: true,
        ..LearningSettings::default()
    };
    write_settings(temp.path(), &settings).unwrap();

    let engine = KnowledgeEngine::new(temp.path(), vec![git_repo.path().to_path_buf()], None);
    let art_keep = base_artifact(
        "know-keep",
        "auth-keep",
        "Old Auth Title",
        repo_name,
        &rev,
        commits.clone(),
    );
    let art_drop = base_artifact(
        "know-drop",
        "auth-drop",
        "Duplicate Auth Entry",
        repo_name,
        &rev,
        commits,
    );
    engine.store().save(&art_keep).unwrap();
    engine.store().save(&art_drop).unwrap();

    let mut after_keep = art_keep.clone();
    after_keep.title = "Consolidated Quantum Auth".into();
    after_keep.body = "Consolidated quantum rotation summary.".into();

    let mut after_drop = art_drop.clone();
    after_drop.status = KnowledgeStatus::Archived;

    let report = DreamingReport {
        id: "dream-proj-1".into(),
        schema_version: 1,
        created_at: "2027-01-01T11:00:00Z".into(),
        status: DreamingStatus::Proposed,
        summary: "Consolidate auth entries".into(),
        inputs: None,
        considered: 2,
        omitted: 0,
        changes: vec![
            DreamingChange {
                before: art_keep.clone(),
                after: after_keep,
                reason: "Tighten title".into(),
            },
            DreamingChange {
                before: art_drop.clone(),
                after: after_drop,
                reason: "Archive duplicate".into(),
            },
        ],
        decisions: Vec::new(),
        in_effect: None,
    };

    engine.dreaming().save(&report).unwrap();
    engine
        .dreaming()
        .decide(
            "dream-proj-1",
            DreamingDecision::Apply,
            engine.store(),
            &repos,
            &settings,
        )
        .await
        .unwrap();

    // 1. projected_knowledge_artifacts & current_verified_artifacts reflect applied changes.
    let projected = projected_knowledge_artifacts(engine.store(), &repos)
        .await
        .unwrap();
    assert!(projected
        .iter()
        .any(|a| a.title == "Consolidated Quantum Auth"));

    let verified =
        current_verified_artifacts(engine.store(), &engine.store().list().unwrap(), &repos)
            .await
            .unwrap();
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].id, "know-keep");
    assert_eq!(verified[0].title, "Consolidated Quantum Auth");

    // 2. search_knowledge reflects projected title and hides archived entry in both modes.
    let hits = search_knowledge(engine.store(), &repos, "quantum", 5, &settings, false)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].artifact.id, "know-keep");

    let unverified_hits = search_knowledge(engine.store(), &repos, "Duplicate", 5, &settings, true)
        .await
        .unwrap();
    assert!(unverified_hits.is_empty());

    // 3. portable pack sees only the single projected active artifact.
    let portable = engine.portable_status().await.unwrap();
    assert_eq!(portable["pending"], 1);
}

struct GatedStudyRunner {
    started: Arc<Notify>,
    release: Arc<Notify>,
    invocations: Arc<AtomicUsize>,
}

#[async_trait]
impl CodebaseStudyRunner for GatedStudyRunner {
    async fn study(
        &self,
        _budget_tokens: u32,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError> {
        self.invocations.fetch_add(1, Ordering::SeqCst);
        self.started.notify_waiters();

        tokio::select! {
            _ = cancel.cancelled() => Err(LearningError::Cancelled),
            _ = self.release.notified() => Ok(CodebaseStudyResult {
                notes: "# Overview\nFinished cleanly.".into(),
                files: vec!["src/auth.rs".into()],
                output_tokens: 42,
                model: Some("demo:study".into()),
            }),
        }
    }
}

#[tokio::test]
async fn codebase_study_is_non_blocking_race_free_and_cancels_on_opt_out() {
    let temp = TempDir::new().unwrap();
    let settings = LearningSettings {
        enabled: true,
        codebase_learnings: true,
        ..LearningSettings::default()
    };
    write_settings(temp.path(), &settings).unwrap();

    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let invocations = Arc::new(AtomicUsize::new(0));
    let runner: Arc<dyn CodebaseStudyRunner> = Arc::new(GatedStudyRunner {
        started: Arc::clone(&started),
        release: Arc::clone(&release),
        invocations: Arc::clone(&invocations),
    });

    let engine = Arc::new(KnowledgeEngine::new(temp.path(), Vec::new(), Some(runner)));
    let runtime = LearningRuntime::new(temp.path().to_path_buf())
        .with_env_enabled(true)
        .with_knowledge_controller(engine.clone());

    // First trigger returns immediately with Studying.
    let first = engine.trigger_codebase_study().await.unwrap();
    assert_eq!(first["status"], "studying");

    // Second concurrent trigger returns Studying without spawning a second runner invocation.
    let second = engine.trigger_codebase_study().await.unwrap();
    assert_eq!(second["status"], "studying");

    started.notified().await;
    assert_eq!(invocations.load(Ordering::SeqCst), 1);

    // Turning off codebaseLearnings cancels the active study immediately.
    runtime
        .update_settings(&json!({ "codebaseLearnings": false }))
        .unwrap();

    for _ in 0..40 {
        let status = engine.study().status().await.unwrap();
        if status.record.status == CodebaseStudyState::Idle {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let final_status = engine.study().status().await.unwrap();
    assert_eq!(final_status.record.status, CodebaseStudyState::Idle);
    assert!(!engine.study().is_studying());

    // Re-enable and verify background study finishes to Ready when released.
    let _ = CodebaseStudyService::new(temp.path(), Vec::new(), None);
    runtime
        .update_settings(&json!({ "codebaseLearnings": true }))
        .unwrap();
    let restart = engine.trigger_codebase_study().await.unwrap();
    assert_eq!(restart["status"], "studying");
    started.notified().await;
    release.notify_waiters();

    for _ in 0..40 {
        let status = engine.study().status().await.unwrap();
        if status.record.status == CodebaseStudyState::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let ready = engine.study().status().await.unwrap();
    assert_eq!(ready.record.status, CodebaseStudyState::Ready);
}

#[tokio::test]
async fn portable_gate_removal_stalled_profile_notes_and_dynamic_model_check() {
    let git_repo = init_temp_git_repo();
    let temp = TempDir::new().unwrap();
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();
    let rev = write_matching_event(temp.path(), "int-1");
    let repos = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits = capture_source_commits(&repos);

    // Portable works even when knowledge is false (enabled && portable).
    let portable_only = LearningSettings {
        enabled: true,
        knowledge: false,
        portable: true,
        profile: true,
        portable_notes: true,
        ..LearningSettings::default()
    };
    ensure_portable_active(&portable_only).unwrap();

    let full_settings = LearningSettings {
        enabled: true,
        knowledge: true,
        portable: true,
        profile: true,
        portable_notes: true,
        ..LearningSettings::default()
    };
    write_settings(temp.path(), &full_settings).unwrap();

    // Write profile/notes.json and one pending finding + one failed rewrite_portable job.
    write_json_atomic(
        temp.path(),
        Path::new("profile/notes.json"),
        &json!({
            "schema_version": 1,
            "notes": [{
                "id": "note-1",
                "kind": "preference",
                "statement": "Prefer concise answers",
                "evidence": "keep it short",
                "source_interactions": ["int-1"],
                "created_at": "2027-01-01T00:00:00Z",
                "updated_at": "2027-01-01T00:00:00Z"
            }]
        }),
    )
    .unwrap();

    let model_available = Arc::new(AtomicBool::new(false));
    let flag_clone = Arc::clone(&model_available);
    let engine = KnowledgeEngine::new(temp.path(), vec![git_repo.path().to_path_buf()], None)
        .with_learning_model_check(Arc::new(move || flag_clone.load(Ordering::Relaxed)));

    let art = base_artifact("know-p1", "p-one", "Portable One", repo_name, &rev, commits);
    engine.store().save(&art).unwrap();

    // Publish pack files, then verify disabling portable removes them.
    let pack = engine.assemble_portable_pack().await.unwrap();
    assert_eq!(pack.notes.len(), 1);
    engine.portable().publish(&pack, &full_settings).unwrap();
    assert!(engine.portable().markdown_path().exists());

    // Create a failed rewrite_portable job -> stalled appears in portable_status.
    let queue = DurableJobQueue::new(temp.path().to_path_buf());
    let now = Utc::now();
    let job = queue
        .enqueue(
            JobKind::RewritePortable,
            "portable-backfill",
            EnqueueOptions::default(),
        )
        .unwrap();
    let claimed = queue
        .claim(Some(JobKind::RewritePortable), false, now)
        .unwrap()
        .unwrap();
    let _ = queue
        .fail(
            &claimed,
            FailureCategory::ProviderUnavailable,
            "upstream 503 sk-ant-secret1234567890",
            Some(false),
            now,
        )
        .unwrap();
    assert_eq!(job.kind, JobKind::RewritePortable);

    let status_no_model = engine.portable_status().await.unwrap();
    assert_eq!(status_no_model["learning_model"], false);
    assert_eq!(status_no_model["notes"], 1);
    assert_eq!(status_no_model["stalled"]["outage"], true);
    assert!(!status_no_model["stalled"]["error"]
        .as_str()
        .unwrap()
        .contains("sk-ant-secret1234567890"));

    model_available.store(true, Ordering::Relaxed);
    let status_with_model = engine.portable_status().await.unwrap();
    assert_eq!(status_with_model["learning_model"], true);

    // Turning off portable deletes published memory.{md,json}.
    let runtime = LearningRuntime::new(temp.path().to_path_buf()).with_env_enabled(true);
    runtime
        .update_settings(&json!({ "portable": false }))
        .unwrap();
    assert!(!PortableStore::new(temp.path()).markdown_path().exists());
    assert!(!PortableStore::new(temp.path()).json_path().exists());
}

#[test]
fn queue_status_snapshot_returns_integer_active_live_working_and_redacted_job_error() {
    let temp = TempDir::new().unwrap();
    let settings = LearningSettings {
        enabled: true,
        datasets: true,
        knowledge: false,
        ..LearningSettings::default()
    };
    write_settings(temp.path(), &settings).unwrap();

    let queue = DurableJobQueue::new(temp.path().to_path_buf());
    let now = Utc::now();

    // Enabled pending job + disabled pending job.
    let ds_job = queue
        .enqueue(JobKind::ExtractDataset, "int-a", EnqueueOptions::default())
        .unwrap();
    let _kn_job = queue
        .enqueue(
            JobKind::ExtractKnowledge,
            "int-b",
            EnqueueOptions::default(),
        )
        .unwrap();

    let snap = queue.status_snapshot(None).unwrap();
    assert_eq!(snap["pending"], 2);
    assert_eq!(snap["active"], 1); // Only ExtractDataset is enabled; integer!
    assert_eq!(snap["working"], false);

    let snap_live = queue.status_snapshot_with_worker(None, true).unwrap();
    assert_eq!(snap_live["working"], true);

    // Fail the job with a secret and future backoff -> active drops to 0 and single-job redacts error.
    let claimed = queue
        .claim(Some(JobKind::ExtractDataset), false, now)
        .unwrap()
        .unwrap();
    let _ = queue
        .fail(
            &claimed,
            FailureCategory::NetworkError,
            "api_key=supersecret999",
            Some(true),
            now,
        )
        .unwrap();

    let after_fail = queue.status_snapshot(None).unwrap();
    assert_eq!(after_fail["active"], 0); // Backoff is in the future!

    let single = queue.status_snapshot(Some(&ds_job.job_id)).unwrap();
    assert!(!single["last_error"]
        .as_str()
        .unwrap()
        .contains("supersecret999"));
    assert!(single["last_error"]
        .as_str()
        .unwrap()
        .contains("[REDACTED]"));

    let _future = now + ChronoDuration::hours(1);
}

#[tokio::test]
async fn security_resilience_freshness_redaction_and_feedback_downgrade_fixes() {
    let temp = TempDir::new().unwrap();

    // 1. Corrupt settings.json -> paused defaults (enabled = false), not Err.
    fs::write(temp.path().join("settings.json"), "{not valid json").unwrap();
    let recovered = read_settings(temp.path()).unwrap();
    assert!(!recovered.enabled);

    // 2. Symlinked root is rejected.
    #[cfg(unix)]
    {
        let real = TempDir::new().unwrap();
        let link_parent = TempDir::new().unwrap();
        let link = link_parent.path().join("learning-link");
        std::os::unix::fs::symlink(real.path(), &link).unwrap();
        let err = resolve_contained_path(&link, Path::new("settings.json")).unwrap_err();
        assert!(matches!(err, LearningError::InvalidInput(_)));
    }

    // 3. read_jsonl_lines skips malformed/truncated lines instead of erroring.
    let jsonl_path = temp.path().join("events/log.jsonl");
    fs::create_dir_all(jsonl_path.parent().unwrap()).unwrap();
    fs::write(&jsonl_path, "{\"ok\":1}\n{truncated\n{\"ok\":2}\n").unwrap();
    let rows: Vec<Value> = read_jsonl_lines(temp.path(), Path::new("events/log.jsonl")).unwrap();
    assert_eq!(rows.len(), 2);

    // 4. Corrupt dream-*.json returns Ok(None).
    fs::create_dir_all(temp.path().join("dreaming")).unwrap();
    fs::write(temp.path().join("dreaming/dream-corrupt.json"), "{broken").unwrap();
    assert!(DreamingStore::new(temp.path())
        .get("dream-corrupt")
        .unwrap()
        .is_none());

    // 5. render_knowledge_body(&[]) returns empty string without panicking.
    assert!(render_knowledge_body(&[]).is_empty());

    // 6. Freshness: empty git diff stays fresh; dash-prefixed ref is rejected; empty cited_repos non-user is stale.
    let git_repo = init_temp_git_repo();
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();
    let repos_before = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits_before = capture_source_commits(&repos_before);

    git(git_repo.path(), &["commit", "--allow-empty", "-m", "empty"]);
    let repos_after = capture_repositories(&[git_repo.path().to_path_buf()]).await;

    let art = base_artifact(
        "know-empty-diff",
        "empty-diff",
        "Empty Diff",
        repo_name,
        "rev",
        commits_before,
    );
    assert!(check_commit_freshness(&art, &repos_after).await.fresh);

    let mut bad_ref_art = art.clone();
    bad_ref_art
        .source_commits
        .insert(repo_name.to_owned(), "--output=/tmp/pwn".into());
    assert!(
        !check_commit_freshness(&bad_ref_art, &repos_after)
            .await
            .fresh
    );

    let mut no_repos_art = art.clone();
    no_repos_art.repositories.clear();
    no_repos_art.source_commits.clear();
    no_repos_art.source_refs = None;
    no_repos_art.verification = None;
    assert!(
        !check_commit_freshness(&no_repos_art, &repos_after)
            .await
            .fresh
    );

    // 7. Secret redaction fixes.
    let metrics = json!({
        "retrieved_tokens": 120,
        "input_tokens": 500,
        "output_tokens": 250,
        "token_usage": { "input": 500, "output": 250 },
        "access_token": "secret-val"
    });
    let redacted_learning = redact_secrets(&metrics);
    assert_eq!(redacted_learning["retrieved_tokens"], 120);
    assert_eq!(redacted_learning["input_tokens"], 500);
    assert_eq!(redacted_learning["output_tokens"], 250);
    assert_eq!(redacted_learning["token_usage"]["input"], 500);
    assert_eq!(redacted_learning["access_token"], "[REDACTED]");

    let redacted_knowledge = redact_json(&metrics);
    assert_eq!(redacted_knowledge["retrieved_tokens"], 120);
    assert_eq!(redacted_knowledge["access_token"], "[REDACTED]");

    let line = redact_text("foo=sk-ant-1234567890abcdef and Bearer\tmySecretJwtToken==");
    assert!(!line.contains("sk-ant-1234567890abcdef"));
    assert!(!line.contains("mySecretJwtToken"));

    let unterminated = redact_str("prefix -----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA");
    assert_eq!(unterminated, "prefix [REDACTED PRIVATE KEY]");

    // 8. record_session_with_parent, feedback downgrade, and eval promotion enqueueing.
    let rt_dir = TempDir::new().unwrap();
    write_settings(rt_dir.path(), &LearningSettings::default()).unwrap();
    let runtime = LearningRuntime::new(rt_dir.path().to_path_buf()).with_env_enabled(true);
    let events = EventStore::new(rt_dir.path().to_path_buf());
    let messages = vec![
        json!({ "id": "u1", "role": "user", "parts": [{ "type": "text", "text": "Where is auth?" }] }),
        json!({
            "id": "a1",
            "role": "assistant",
            "parts": [
                {
                    "type": "tool-search_code",
                    "toolCallId": "tc1",
                    "input": { "query": "auth" },
                    "output": { "results": [{ "repo": "repo", "path": "src/auth.rs", "symbol": "rotate", "snippet": "pub fn rotate() {}" }] }
                },
                { "type": "text", "text": "src/auth.rs defines rotate." }
            ]
        }),
    ];
    let attempts = record_session_with_parent(
        &events,
        "child-chat",
        &messages,
        &[RepositoryVersion {
            path: "/repo".into(),
            branch: Some("main".into()),
            commit: Some("abc".into()),
        }],
        Some("parent-int-1"),
    )
    .unwrap();
    assert_eq!(
        attempts[0].parent_interaction_id.as_deref(),
        Some("parent-int-1")
    );

    // Positive feedback then downgrade to not_useful -> invalidates artifact & re-queues ExtractKnowledge.
    let interaction_id = attempts[0].interaction_id.clone();
    runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "child-chat".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: None,
        })
        .unwrap();

    // Extract candidates and promote one to Eval -> enqueues EvaluateOutput job!
    let extracted = runtime.datasets.extract(&interaction_id, None).unwrap();
    let cand = extracted.first().unwrap();
    let promoted = runtime
        .review_candidate(
            &cand.id,
            "eval",
            Some(json!({ "files": ["src/auth.rs"], "expected": "rotate" })),
        )
        .unwrap();
    assert_eq!(promoted["state"], "eval");
    let eval_jobs: Vec<LearningJob> = runtime
        .queue
        .list(JobStatus::Pending)
        .unwrap()
        .into_iter()
        .filter(|j| j.kind == JobKind::EvaluateOutput)
        .collect();
    assert_eq!(eval_jobs.len(), 1);
    assert_eq!(eval_jobs[0].interaction_id, cand.id);

    // Save an active artifact referencing interaction_id, complete the first ExtractKnowledge job, then downgrade.
    let ks = KnowledgeStore::new(rt_dir.path());
    let mut linked = base_artifact(
        "know-linked",
        "linked-auth",
        "Linked Auth",
        "repo",
        "r",
        BTreeMap::new(),
    );
    linked.source_interactions = vec![interaction_id.clone()];
    ks.save(&linked).unwrap();

    let claimed_kn = runtime
        .queue
        .claim(Some(JobKind::ExtractKnowledge), false, Utc::now())
        .unwrap()
        .unwrap();
    runtime.queue.complete(&claimed_kn, Utc::now()).unwrap();

    let downgraded = runtime
        .submit_feedback(&FeedbackSubmission {
            conversation_id: "child-chat".into(),
            message_id: "a1".into(),
            rating: 0,
            label: "not_useful".into(),
            reason: Some("actually wrong".into()),
        })
        .unwrap();
    assert!(downgraded.get("jobId").is_some());
    assert_eq!(
        ks.get(KnowledgeCategory::Services, "linked-auth")
            .unwrap()
            .unwrap()
            .status,
        KnowledgeStatus::NeedsVerification
    );
    let _ = DatasetBucket::Eval;
}
