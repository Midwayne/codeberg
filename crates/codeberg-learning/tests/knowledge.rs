//! Integration tests for `codeberg_learning::knowledge`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_learning::knowledge::artifact_io::{parse_artifact, serialize_artifact};
use codeberg_learning::knowledge::{
    capture_repositories, capture_source_commits, check_commit_freshness, format_knowledge_context,
    format_knowledge_index, rank_knowledge, search_knowledge, stable_id, strip_user_notes,
    with_user_notes, CodebaseStudyResult, CodebaseStudyRunner, CodebaseStudyService,
    CodebaseStudyState, DreamingChange, DreamingDecision, DreamingReport, DreamingStatus,
    ExtractionInput, ExtractionOutcome, KnowledgeArtifact, KnowledgeCategory, KnowledgeConfidence,
    KnowledgeEngine, KnowledgeExtractor, KnowledgeStatus, KnowledgeStore, KnowledgeWatcher,
    PortableStore, SourceObservation, SourceRef, UserConfirmedNote, USER_NOTES_HEADING,
};
use codeberg_learning::{write_settings, KnowledgeController, LearningError, LearningSettings};
use codeberg_llm::{
    ContentBlock, DemoProvider, FinishReason, LlmError, LlmProvider, ModelEventStream,
    ModelRequest, ModelResponse, ModelTarget, TokenUsage,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

struct StaticProvider {
    reply: String,
}

#[async_trait]
impl LlmProvider for StaticProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        Err(LlmError::Configuration("stream unused in test".into()))
    }

    async fn generate(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        Ok(ModelResponse {
            content: vec![ContentBlock::Text {
                text: self.reply.clone(),
            }],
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

struct MockStudyRunner {
    result: Result<CodebaseStudyResult, String>,
}

#[async_trait]
impl CodebaseStudyRunner for MockStudyRunner {
    async fn study(
        &self,
        _budget_tokens: u32,
        _cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError> {
        match &self.result {
            Ok(res) => Ok(res.clone()),
            Err(msg) => Err(LearningError::Storage(msg.clone())),
        }
    }
}

fn demo_target() -> ModelTarget {
    ModelTarget::new("demo", "demo")
}

fn enabled_settings() -> LearningSettings {
    LearningSettings {
        enabled: true,
        knowledge: true,
        knowledge_recall: true,
        codebase_learnings: true,
        portable: true,
        ..LearningSettings::default()
    }
}

fn sample_artifact(category: KnowledgeCategory, slug: &str, title: &str) -> KnowledgeArtifact {
    let note = UserConfirmedNote {
        interaction_id: "int-1".into(),
        source_revision: "rev-1".into(),
        text: "Unverified provisional note".into(),
        confirmed_at: "2027-01-01T10:11:00Z".into(),
        provenance: "user_confirmed".into(),
    };

    let mut source_revisions = HashMap::new();
    source_revisions.insert("int-1".into(), "rev-1".into());

    KnowledgeArtifact {
        id: stable_id("knowledge", &[category.as_str(), slug]),
        title: title.into(),
        category,
        slug: slug.into(),
        created_at: "2027-01-01T10:00:00Z".into(),
        updated_at: "2027-01-01T10:10:00Z".into(),
        last_verified_at: "2027-01-01T10:10:00Z".into(),
        repositories: vec!["repo".into()],
        source_interactions: vec!["int-1".into()],
        historical_source_interactions: Vec::new(),
        source_revision: Some("rev-1".into()),
        source_revisions: Some(source_revisions),
        source_commits: BTreeMap::from([("repo".into(), "abc123".into())]),
        source_refs: None,
        source_hashes: None,
        claims: None,
        related_ids: Vec::new(),
        merged_into: None,
        verification: None,
        user_confirmed_notes: Some(vec![note.clone()]),
        confidence: KnowledgeConfidence::High,
        status: KnowledgeStatus::Active,
        body: with_user_notes("AuthService rotates refresh tokens.", Some(&[note])),
        extra: Default::default(),
    }
}

fn write_matching_event(root: &Path, interaction_id: &str) -> String {
    let events_dir = root.join("events");
    fs::create_dir_all(&events_dir).unwrap();

    let attempt = json!({
        "type": "attempt_recorded",
        "attempt": { "attempt_id": "att-1", "interaction_id": interaction_id }
    });
    let feedback = json!({
        "type": "feedback_recorded",
        "feedback": { "feedback_id": "fb-1", "attempt_id": "att-1" }
    });
    let content = format!("{attempt}\n{feedback}\n");
    fs::write(events_dir.join("2027-01-01.jsonl"), content).unwrap();

    let payload = json!({ "attempts": ["att-1"], "feedback": ["fb-1"] }).to_string();
    hex::encode(Sha256::digest(payload.as_bytes()))
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn init_temp_git_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    run_git(dir.path(), &["init"]);
    run_git(dir.path(), &["config", "user.email", "test@example.com"]);
    run_git(dir.path(), &["config", "user.name", "Test User"]);

    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/auth.rs"), "pub fn rotate_token() {}\n").unwrap();
    fs::write(dir.path().join("README.md"), "initial\n").unwrap();

    run_git(dir.path(), &["add", "."]);
    run_git(dir.path(), &["commit", "-m", "initial"]);

    dir
}

#[test]
fn artifact_crud_schema_parity_legacy_read_dedup_and_redaction() {
    let temp = TempDir::new().unwrap();
    let store = KnowledgeStore::new(temp.path());

    let mut first = sample_artifact(
        KnowledgeCategory::Services,
        "auth-refresh-flow",
        "AuthService refresh token flow",
    );
    first.body = format!(
        "{}\nAuthorization: Bearer topsecret123456\nAPI_KEY=sk-ant-api03-abcdefghijklmno",
        first.body
    );

    let saved = store.upsert(first, true).unwrap();
    let disk_path = temp.path().join("knowledge/services/auth-refresh-flow.md");
    assert!(disk_path.exists());

    let raw = fs::read_to_string(&disk_path).unwrap();
    assert!(raw.starts_with("---\n"));
    assert!(!raw.contains("topsecret123456"));
    assert!(!raw.contains("sk-ant-api03-abcdefghijklmno"));

    let (meta_str, _) = raw
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap();
    let meta: Value = serde_json::from_str(meta_str).unwrap();

    assert_eq!(meta["confidence"], "high");
    assert!(meta["source_commits"].is_object());
    assert!(meta.get("body").is_none());
    assert!(meta["source_interactions"].is_array());
    assert!(meta["user_confirmed_notes"].is_array());

    // Verify legacy f64 confidence and array source_commits deserialize cleanly.
    let legacy_md = "---\n{\
        \"id\": \"know-legacy\",\
        \"category\": \"services\",\
        \"title\": \"Legacy finding\",\
        \"status\": \"active\",\
        \"confidence\": 0.92,\
        \"source_interactions\": [\"int-1\"],\
        \"source_commits\": [],\
        \"updated_at\": \"2027-01-01T10:10:00Z\"\
    }\n---\n\nBody text.\n";
    let parsed_legacy = parse_artifact(legacy_md).unwrap();
    assert_eq!(parsed_legacy.confidence, KnowledgeConfidence::High);
    assert!(parsed_legacy.source_commits.is_empty());

    // Near-duplicate title in the same category should be archived and merged_into new artifact.
    let second = sample_artifact(
        KnowledgeCategory::Services,
        "auth-refresh-token-v2",
        "AuthService refresh token flow",
    );
    let saved_v2 = store.upsert(second, true).unwrap();
    let old = store
        .get(KnowledgeCategory::Services, "auth-refresh-flow")
        .unwrap()
        .unwrap();

    assert_eq!(old.status, KnowledgeStatus::Archived);
    assert_eq!(old.merged_into.as_deref(), Some(saved_v2.id.as_str()));
    assert_ne!(saved.id, saved_v2.id);

    // Invalid slugs must be rejected.
    assert!(store.get(KnowledgeCategory::Services, "../escape").is_err());

    // Deleting removes the file.
    assert!(store
        .delete(KnowledgeCategory::Services, "auth-refresh-flow")
        .unwrap());
    assert!(!store
        .delete(KnowledgeCategory::Services, "auth-refresh-flow")
        .unwrap());

    let round_tripped = parse_artifact(&serialize_artifact(&saved_v2).unwrap()).unwrap();
    assert_eq!(round_tripped.slug, saved_v2.slug);
}

#[tokio::test]
async fn extraction_handles_demo_none_upsert_alias_and_confidence_cap() {
    let temp = TempDir::new().unwrap();
    let store = KnowledgeStore::new(temp.path());
    let settings = enabled_settings();

    let input = ExtractionInput {
        refresh: false,
        interaction_id: "int-1".into(),
        source_revision: "rev-1".into(),
        attempt_id: "att-1".into(),
        user_query: "How does token rotation work?".into(),
        answer: "rotate_token replaces the refresh token.".into(),
        feedback_label: Some("mostly_correct".into()),
        feedback_reason: Some("Minor omission".into()),
        repositories: Vec::new(),
        existing_artifacts: Vec::new(),
        observations: vec![SourceObservation {
            repo: "repo".into(),
            path: "src/auth.rs".into(),
            symbol: Some("rotate_token".into()),
            commit: Some("abc123".into()),
            hash: Some("deadbeef".into()),
            excerpt: Some("pub fn rotate_token() {\n    issue_new_token();\n}\n".into()),
            excerpt_start_line: Some(10),
            truncated: false,
            unavailable: None,
        }],
    };

    let demo = KnowledgeExtractor::new(Arc::new(DemoProvider::new(0)), demo_target());
    let demo_out = demo
        .extract(&input, &store, &settings, CancellationToken::new())
        .await
        .unwrap();
    assert!(matches!(demo_out, ExtractionOutcome::None { .. }));

    let upsert_json = json!({
        "action": "create",
        "reason": "Grounded rotation flow",
        "category": "services",
        "slug": "token-rotation",
        "title": "Token rotation",
        "confidence": "high",
        "status": "active",
        "claims": [{
            "statement": "rotate_token issues a new refresh token",
            "evidence": [{
                "repo": "repo",
                "path": "src/auth.rs",
                "quote": "issue_new_token();",
                "symbol": "rotate_token"
            }]
        }]
    });
    let fenced_reply = format!("Here is the update:\n```json\n{upsert_json}\n```");

    let extractor = KnowledgeExtractor::new(
        Arc::new(StaticProvider {
            reply: fenced_reply,
        }),
        demo_target(),
    );
    let outcome = extractor
        .extract(&input, &store, &settings, CancellationToken::new())
        .await
        .unwrap();

    let ExtractionOutcome::Upserted(artifact) = outcome else {
        panic!("expected Upserted outcome, got {outcome:?}");
    };
    assert_eq!(artifact.slug, "token-rotation");
    assert_eq!(artifact.confidence, KnowledgeConfidence::Medium);
    assert_eq!(
        artifact.claims.as_ref().unwrap()[0].evidence[0].start_line,
        Some(11)
    );

    let bad_quote = json!({
        "action": "update",
        "category": "services",
        "slug": "token-rotation",
        "title": "Token rotation",
        "confidence": "medium",
        "status": "active",
        "claims": [{
            "statement": "unsupported claim",
            "evidence": [{
                "repo": "repo",
                "path": "src/auth.rs",
                "quote": "does_not_exist_in_source();"
            }]
        }]
    });
    let bad_extractor = KnowledgeExtractor::new(
        Arc::new(StaticProvider {
            reply: bad_quote.to_string(),
        }),
        demo_target(),
    );
    let skipped = bad_extractor
        .extract(&input, &store, &settings, CancellationToken::new())
        .await
        .unwrap();
    assert!(matches!(skipped, ExtractionOutcome::Skipped { .. }));
}

#[tokio::test]
async fn commit_freshness_and_watcher_detect_changes_in_temp_git_repo() {
    let git_repo = init_temp_git_repo();
    let learning_dir = TempDir::new().unwrap();
    let store = KnowledgeStore::new(learning_dir.path());
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();

    let repos_v1 = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits_v1 = capture_source_commits(&repos_v1);

    let mut artifact = sample_artifact(KnowledgeCategory::Services, "auth-file", "Auth handler");
    artifact.repositories = vec![repo_name.to_owned()];
    artifact.source_commits = commits_v1;
    artifact.source_refs = Some(vec![SourceRef {
        repo: git_repo.path().to_string_lossy().into_owned(),
        path: "src/auth.rs".into(),
        symbol: Some("rotate_token".into()),
    }]);
    let saved = store.save(&artifact).unwrap();

    // Fresh at original commit.
    assert!(check_commit_freshness(&saved, &repos_v1).await.fresh);

    // Unrelated commit touching README.md keeps the cited artifact fresh.
    fs::write(git_repo.path().join("README.md"), "updated docs\n").unwrap();
    run_git(git_repo.path(), &["add", "README.md"]);
    run_git(git_repo.path(), &["commit", "-m", "docs"]);
    let repos_v2 = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    assert!(check_commit_freshness(&saved, &repos_v2).await.fresh);

    // Commit touching referenced src/auth.rs marks artifact stale.
    fs::write(
        git_repo.path().join("src/auth.rs"),
        "pub fn rotate_token() { /* v2 */ }\n",
    )
    .unwrap();
    run_git(git_repo.path(), &["add", "src/auth.rs"]);
    run_git(git_repo.path(), &["commit", "-m", "change auth"]);

    let watcher = KnowledgeWatcher::new(store.clone(), vec![git_repo.path().to_path_buf()]);
    assert_eq!(watcher.sync().await.unwrap(), 1);
    let stale_ids = watcher.scan_once().await.unwrap();
    assert_eq!(stale_ids, vec![saved.id.clone()]);

    let updated = store
        .get(KnowledgeCategory::Services, "auth-file")
        .unwrap()
        .unwrap();
    assert_eq!(updated.status, KnowledgeStatus::NeedsVerification);
}

#[tokio::test]
async fn retrieval_ranks_bm25_and_strips_unverified_user_notes() {
    let git_repo = init_temp_git_repo();
    let learning_dir = TempDir::new().unwrap();
    let store = KnowledgeStore::new(learning_dir.path());
    let settings = enabled_settings();
    let rev = write_matching_event(learning_dir.path(), "int-1");
    let repos = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits = capture_source_commits(&repos);
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();

    let mut target = sample_artifact(
        KnowledgeCategory::Services,
        "refresh-rotator",
        "RefreshRotator contract",
    );
    target.repositories = vec![repo_name.to_owned()];
    target.source_revision = Some(rev.clone());
    target.source_revisions = Some(HashMap::from([("int-1".into(), rev.clone())]));
    target.source_commits = commits.clone();
    store.save(&target).unwrap();

    let mut proc_art = sample_artifact(
        KnowledgeCategory::Procedures,
        "deploy-check",
        "Deploy check workflow",
    );
    proc_art.repositories = vec![repo_name.to_owned()];
    proc_art.source_revision = Some(rev.clone());
    proc_art.source_revisions = Some(HashMap::from([("int-1".into(), rev)]));
    proc_art.source_commits = commits;
    proc_art.body = "Check rollout health.\n\n1. Run smoke tests\n2. Inspect metrics".into();
    store.save(&proc_art).unwrap();

    let ranked = rank_knowledge("RefreshRotator", &[target.clone(), proc_art.clone()]);
    assert_eq!(ranked[0].artifact.slug, "refresh-rotator");

    let hits = search_knowledge(&store, &repos, "RefreshRotator", 5, &settings, false)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].artifact.user_confirmed_notes.is_none());
    assert!(!hits[0].artifact.body.contains(USER_NOTES_HEADING));

    let context = format_knowledge_context(&hits);
    assert!(!context.contains("Unverified provisional note"));
    assert_eq!(strip_user_notes(&target).user_confirmed_notes, None);

    let index = format_knowledge_index(&[target, proc_art], &settings);
    let proc_pos = index.find("procedures/deploy-check").unwrap();
    let svc_pos = index.find("services/refresh-rotator").unwrap();
    assert!(proc_pos < svc_pos);
}

#[tokio::test]
async fn codebase_study_persists_ready_and_redacts_failed_errors() {
    let temp = TempDir::new().unwrap();
    let settings = enabled_settings();
    write_settings(temp.path(), &settings).unwrap();

    let ok_runner = Arc::new(MockStudyRunner {
        result: Ok(CodebaseStudyResult {
            notes: "## Overview\nRust learning crate.".into(),
            files: vec!["src/lib.rs".into()],
            output_tokens: 42,
            model: Some("mock:study".into()),
        }),
    });
    let service = CodebaseStudyService::new(temp.path(), Vec::new(), Some(ok_runner));
    let ready = service.run_study(CancellationToken::new()).await.unwrap();
    assert_eq!(ready.record.status, CodebaseStudyState::Ready);
    assert!(service.context().unwrap().contains("Rust learning crate."));

    let fail_runner = Arc::new(MockStudyRunner {
        result: Err(
            "upstream failed: Bearer secret-token-xyz sk-ant-api03-1234567890abcdef".into(),
        ),
    });
    let failing = CodebaseStudyService::new(temp.path(), Vec::new(), Some(fail_runner));
    let failed = failing.run_study(CancellationToken::new()).await.unwrap();

    assert_eq!(failed.record.status, CodebaseStudyState::Failed);
    assert_eq!(
        failed.record.notes.as_deref(),
        Some("## Overview\nRust learning crate.")
    );
    let err_msg = failed.record.error.unwrap();
    assert!(!err_msg.contains("secret-token-xyz"));
    assert!(!err_msg.contains("sk-ant-api03-1234567890abcdef"));
}

#[tokio::test]
async fn dreaming_apply_undo_dismiss_and_portable_opt_in_gate() {
    let git_repo = init_temp_git_repo();
    let temp = TempDir::new().unwrap();
    let repo_name = git_repo.path().file_name().unwrap().to_str().unwrap();
    let rev = write_matching_event(temp.path(), "int-1");
    let repos = capture_repositories(&[git_repo.path().to_path_buf()]).await;
    let commits = capture_source_commits(&repos);

    // Default settings have portable = false -> 409 Conflict.
    write_settings(temp.path(), &LearningSettings::default()).unwrap();
    let engine = KnowledgeEngine::new(temp.path(), vec![git_repo.path().to_path_buf()], None);
    let err = engine.export_portable("json").await.unwrap_err();
    assert_eq!(err.http_status(), 409);

    // Enable knowledge + portable.
    let settings = enabled_settings();
    write_settings(temp.path(), &settings).unwrap();

    let mut before = sample_artifact(KnowledgeCategory::Services, "svc-one", "Service One");
    before.repositories = vec![repo_name.to_owned()];
    before.source_revision = Some(rev.clone());
    before.source_revisions = Some(HashMap::from([("int-1".into(), rev.clone())]));
    before.source_commits = commits.clone();
    let saved_before = engine.store().save(&before).unwrap();

    let mut after = saved_before.clone();
    after.title = "Service One (consolidated)".into();

    let report = DreamingReport {
        schema_version: 1,
        id: "dream-001".into(),
        created_at: "2027-01-01T12:00:00Z".into(),
        summary: "Tighten title".into(),
        inputs: None,
        considered: 1,
        omitted: 0,
        changes: vec![DreamingChange {
            before: saved_before.clone(),
            after,
            reason: "clearer title".into(),
        }],
        status: DreamingStatus::Proposed,
        decisions: Vec::new(),
        in_effect: None,
    };
    engine.dreaming().save(&report).unwrap();

    let applied = engine.decide_dreaming("dream-001", "apply").await.unwrap();
    assert_eq!(applied["status"], "applied");
    assert_eq!(applied["in_effect"], true);
    assert!(temp
        .path()
        .join("dreaming/dream-001/00000001.json")
        .exists());

    // Applying again conflicts (409).
    let dup = engine
        .decide_dreaming("dream-001", "apply")
        .await
        .unwrap_err();
    assert_eq!(dup.http_status(), 409);

    // Editing the underlying artifact stops the applied report from being in_effect.
    let mut drifted = saved_before.clone();
    drifted.body = "Modified externally after dreaming apply.".into();
    engine.store().save(&drifted).unwrap();
    assert!(!engine
        .dreaming()
        .in_effect(engine.store(), &repos)
        .await
        .unwrap()
        .contains("dream-001"));
    engine.store().save(&saved_before).unwrap();

    let undone = engine
        .dreaming()
        .decide(
            "dream-001",
            DreamingDecision::Undo,
            engine.store(),
            &repos,
            &settings,
        )
        .await
        .unwrap();
    assert_eq!(undone.status, DreamingStatus::Undone);
    assert!(temp
        .path()
        .join("dreaming/dream-001/00000002.json")
        .exists());

    let mut dismiss_report = report.clone();
    dismiss_report.id = "dream-002".into();
    engine.dreaming().save(&dismiss_report).unwrap();
    let dismissed = engine
        .decide_dreaming("dream-002", "dismiss")
        .await
        .unwrap();
    assert_eq!(dismissed["status"], "dismissed");

    // Queue dreaming request writes under jobs/pending/ and appears in dashboard.
    let queued = engine.request_dreaming().await.unwrap();
    assert_eq!(queued["type"], "consolidate_knowledge");
    let dashboard = engine
        .dreaming()
        .dashboard(engine.store(), &repos, &settings)
        .await
        .unwrap();
    assert_eq!(dashboard["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(dashboard["jobs"][0]["job_id"], queued["job_id"]);

    // Add a procedure artifact (auto-converted without LLM) and export json + markdown.
    let mut proc_art = sample_artifact(
        KnowledgeCategory::Procedures,
        "run-checks",
        "Run verification checks",
    );
    proc_art.repositories = vec![repo_name.to_owned()];
    proc_art.source_revision = Some(rev.clone());
    proc_art.source_revisions = Some(HashMap::from([("int-1".into(), rev)]));
    proc_art.source_commits = commits;
    proc_art.body = "Run local checks.\n\n1. Run cargo test\n2. Run clippy".into();
    engine.store().save(&proc_art).unwrap();

    let status = engine.portable_status().await.unwrap();
    assert_eq!(status["entries"], 1);
    assert_eq!(status["pending"], 1);

    let json_pack = engine.export_portable("json").await.unwrap();
    assert_eq!(json_pack.extension, "json");
    let parsed_pack: Value = serde_json::from_slice(&json_pack.body).unwrap();
    assert_eq!(parsed_pack["schema_version"], 2);
    assert_eq!(parsed_pack["record_type"], "codeberg_portable_memory");

    let md_pack = engine.export_portable("markdown").await.unwrap();
    let md_text = String::from_utf8(md_pack.body).unwrap();
    assert!(md_text.contains("# Codeberg memory"));
    assert!(md_text.contains("## Procedures"));
    assert!(md_text.contains("Run cargo test"));

    let bad_format = engine.export_portable("xml").await.unwrap_err();
    assert_eq!(bad_format.http_status(), 400);

    let portable_store = PortableStore::new(temp.path());
    let pack = serde_json::from_slice(&json_pack.body).unwrap();
    portable_store.publish(&pack, &settings).unwrap();
    assert!(portable_store.markdown_path().exists());
    assert!(portable_store.json_path().exists());
    portable_store.remove_pack().unwrap();
    assert!(!portable_store.markdown_path().exists());
}
