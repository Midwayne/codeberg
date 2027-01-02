//! Integration tests for codeberg-learning: feedback, queue, datasets, evals, and runtime facade.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{Duration, TimeZone, Utc};
use codeberg_learning::learning::{
    classify_failure, extract_examples, feedback_for_message, is_valid_hex_id, record_feedback,
    record_session, score_retrieval_runs, stable_id, DatasetBucket, DatasetKind, DatasetStore,
    DurableJobQueue, EnqueueOptions, EvaluationCandidateOutput, EvaluationConfiguration,
    EvaluationModel, EvaluationStore, EventStore, FailureCategory, FeedbackSubmission, JobKind,
    JobStatus, LearningRuntime, Provenance, RepositoryVersion, RetrievalRun, EXTRACTION_VERSION,
};
use codeberg_learning::traits::{KnowledgeController, PortablePack};
use codeberg_learning::LearningError;
use codeberg_llm::{
    ContentBlock, FinishReason, LlmError, LlmProvider, ModelEventStream, ModelRequest,
    ModelResponse, ModelTarget,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

struct StaticJudgeProvider {
    reply: String,
    calls: Arc<Mutex<Vec<ModelRequest>>>,
}

impl StaticJudgeProvider {
    fn new(reply: impl Into<String>) -> Self {
        Self {
            reply: reply.into(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl LlmProvider for StaticJudgeProvider {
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
        self.calls.lock().unwrap().push(req);

        Ok(ModelResponse {
            content: vec![ContentBlock::Text {
                text: self.reply.clone(),
            }],
            finish_reason: FinishReason::Stop,
            usage: None,
        })
    }
}

struct StubKnowledge;

#[async_trait]
impl KnowledgeController for StubKnowledge {
    async fn codebase_status(&self) -> Result<Value, LearningError> {
        Ok(json!({ "status": "idle", "active": true }))
    }

    async fn trigger_codebase_study(&self) -> Result<Value, LearningError> {
        Ok(json!({ "status": "studying" }))
    }

    async fn request_dreaming(&self) -> Result<Value, LearningError> {
        Ok(json!({ "job_id": "job-dream" }))
    }

    async fn decide_dreaming(&self, report_id: &str, action: &str) -> Result<Value, LearningError> {
        Ok(json!({ "id": report_id, "action": action }))
    }

    async fn portable_status(&self) -> Result<Value, LearningError> {
        Ok(json!({ "entries": 2, "pending": 0 }))
    }

    async fn export_portable(&self, format: &str) -> Result<PortablePack, LearningError> {
        Ok(PortablePack {
            content_type: if format == "json" {
                "application/json; charset=utf-8"
            } else {
                "text/markdown; charset=utf-8"
            },
            extension: if format == "json" { "json" } else { "md" },
            body: b"# Memory".to_vec(),
        })
    }
}

fn sample_messages() -> Vec<Value> {
    vec![
        json!({
            "id": "u1",
            "role": "user",
            "parts": [{ "type": "text", "text": "Where is chunking implemented in backend?" }]
        }),
        json!({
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
                                "start_line": 10,
                                "snippet": "pub fn chunk_file() {}"
                            },
                            {
                                "repo": "repo",
                                "path": "backend/src/distractor.rs",
                                "symbol": "helper",
                                "start_line": 1,
                                "snippet": "pub fn helper() {}"
                            }
                        ]
                    }
                },
                {
                    "type": "text",
                    "text": "Chunking lives in backend/src/chunk.rs inside chunk_file."
                }
            ],
            "metadata": {
                "model": "openai:gpt-5",
                "latencyMs": 120,
                "usage": { "inputTokens": 40, "outputTokens": 15 }
            }
        }),
    ]
}

fn sample_repos() -> Vec<RepositoryVersion> {
    vec![RepositoryVersion {
        path: "/workspace/repo".into(),
        branch: Some("main".into()),
        commit: Some("abc123".into()),
    }]
}

#[test]
fn feedback_records_redacts_and_supersedes_prior_rating() {
    let temp = tempfile::tempdir().unwrap();
    let store = EventStore::new(temp.path().to_path_buf());
    let attempts = record_session(&store, "chat-1", &sample_messages(), &sample_repos()).unwrap();

    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].evidence_used.len(), 1);
    assert_eq!(
        attempts[0].evidence_used[0].path.as_deref(),
        Some("backend/src/chunk.rs")
    );

    let first = record_feedback(
        &store,
        &attempts[0].attempt_id,
        1,
        "partially_useful",
        Some("backend/src/distractor.rs is wrong file token=secret123"),
        None,
    )
    .unwrap();

    assert_eq!(first.supersedes_feedback_id, None);
    assert!(first.reason.as_deref().unwrap().contains("[REDACTED]"));
    assert!(!first.reason.as_deref().unwrap().contains("secret123"));

    let (second, _) = feedback_for_message(
        &store,
        &FeedbackSubmission {
            conversation_id: "chat-1".into(),
            message_id: "a1".into(),
            rating: 3,
            label: "solved".into(),
            reason: Some("exact match".into()),
        },
    )
    .unwrap();

    assert_eq!(
        second.supersedes_feedback_id.as_deref(),
        Some(first.feedback_id.as_str())
    );

    let mismatch = record_feedback(&store, &attempts[0].attempt_id, 3, "not_useful", None, None);
    assert!(matches!(mismatch, Err(LearningError::InvalidInput(_))));
    assert_eq!(mismatch.unwrap_err().http_status(), 400);

    let single =
        codeberg_learning::learning::conversation_feedback(&store, "chat-1", Some("a1")).unwrap();
    assert_eq!(single["label"], "solved");
    assert_eq!(single["rating"], 3);
}

#[test]
fn queue_deduplicates_retries_backs_off_recovers_and_respects_pause() {
    let temp = tempfile::tempdir().unwrap();
    let queue = DurableJobQueue::new(temp.path().to_path_buf());
    let base = Utc.with_ymd_and_hms(2027, 1, 1, 12, 0, 0).unwrap();

    let first = queue
        .enqueue(JobKind::ExtractDataset, "int-1", EnqueueOptions::default())
        .unwrap();
    let dup = queue
        .enqueue(JobKind::ExtractDataset, "int-1", EnqueueOptions::default())
        .unwrap();

    assert_eq!(first.job_id, dup.job_id);
    assert!(is_valid_hex_id(&first.job_id, "job-"));
    assert_eq!(
        first.job_id,
        stable_id("job", &["extract_dataset", "int-1"])
    );

    let paused = queue.claim(None, true, base).unwrap();
    assert!(paused.is_none());

    let claimed = queue.claim(None, false, base).unwrap().unwrap();
    assert_eq!(claimed.attempt_count, 1);
    assert_eq!(claimed.status, JobStatus::Processing);

    let retried = queue
        .fail(
            &claimed,
            classify_failure("429 rate limit", Some(429)),
            "429 rate limit sk-1234567890abcdef",
            None,
            base,
        )
        .unwrap();

    assert_eq!(retried.status, JobStatus::Pending);
    assert_eq!(
        retried.last_error_category,
        Some(FailureCategory::RateLimited)
    );
    assert!(!retried
        .last_error
        .as_deref()
        .unwrap()
        .contains("sk-1234567890abcdef"));
    assert!(queue.claim(None, false, base).unwrap().is_none());

    let mut attempt_job = retried;

    for step in 1..5 {
        let now = base + Duration::hours(step * 5);
        let next = queue.claim(None, false, now).unwrap().unwrap();
        attempt_job = queue
            .fail(&next, FailureCategory::NetworkError, "timeout", None, now)
            .unwrap();
    }

    assert_eq!(attempt_job.status, JobStatus::Failed);
    let recovered = queue
        .recover_after_outage(base + Duration::hours(30))
        .unwrap();
    assert_eq!(recovered, 1);

    let after_recovery = queue
        .claim(None, false, base + Duration::hours(31))
        .unwrap()
        .unwrap();
    queue
        .complete(&after_recovery, base + Duration::hours(31))
        .unwrap();

    let snapshot = queue.status_snapshot(None).unwrap();
    assert_eq!(snapshot["completed"], 1);
    assert_eq!(snapshot["working"], false);
}

#[test]
fn dataset_extracts_promotes_enforces_split_isolation_and_dismisses() {
    let temp = tempfile::tempdir().unwrap();
    let events = EventStore::new(temp.path().to_path_buf());
    let datasets = DatasetStore::new(events.clone());

    let messages = vec![
        sample_messages()[0].clone(),
        json!({
            "id": "a1",
            "role": "assistant",
            "parts": [
                {
                    "type": "tool-search_code",
                    "toolCallId": "tc1",
                    "input": { "query": "chunking" },
                    "output": {
                        "results": [
                            { "repo": "repo", "path": "backend/src/chunk.rs", "symbol": "chunk_file", "snippet": "fn chunk_file() {}" },
                            { "repo": "repo", "path": "backend/src/wrong.rs", "symbol": "wrong", "snippet": "fn wrong() {}" }
                        ]
                    }
                },
                { "type": "text", "text": "Try backend/src/wrong.rs." }
            ]
        }),
        json!({
            "id": "u2",
            "role": "user",
            "parts": [{ "type": "text", "text": "No, look at the actual chunking function." }]
        }),
        sample_messages()[1].clone(),
    ];

    let attempts = record_session(&events, "chat-2", &messages, &sample_repos()).unwrap();
    assert_eq!(attempts.len(), 2);

    record_feedback(
        &events,
        &attempts[0].attempt_id,
        0,
        "not_useful",
        Some("backend/src/wrong.rs is not the file"),
        None,
    )
    .unwrap();
    record_feedback(&events, &attempts[1].attempt_id, 3, "solved", None, None).unwrap();

    let extracted = datasets.extract(&attempts[0].interaction_id, None).unwrap();
    let kinds: Vec<DatasetKind> = extracted.iter().map(|e| e.kind).collect();

    assert!(kinds.contains(&DatasetKind::Retrieval));
    assert!(kinds.contains(&DatasetKind::Sft));
    assert!(kinds.contains(&DatasetKind::Preferences));
    assert!(kinds.contains(&DatasetKind::HardNegatives));
    assert!(kinds.contains(&DatasetKind::Rlvr));

    for example in &extracted {
        assert_eq!(example.extraction_version, EXTRACTION_VERSION);
        assert!(is_valid_hex_id(&example.id, "example-"));
    }

    let retrieval = extracted
        .iter()
        .find(|e| e.kind == DatasetKind::Retrieval)
        .unwrap();
    let sft = extracted
        .iter()
        .find(|e| e.kind == DatasetKind::Sft)
        .unwrap();

    let promoted = datasets
        .promote(
            &retrieval.id,
            DatasetBucket::Eval,
            Provenance::UserConfirmed,
            Some(json!({ "files": ["backend/src/chunk.rs"], "expected": "chunk_file" })),
        )
        .unwrap();

    assert_eq!(promoted.state, "eval");
    assert_eq!(promoted.provenance, Provenance::UserConfirmed);

    let conflict = datasets.promote(
        &sft.id,
        DatasetBucket::Training,
        Provenance::UserConfirmed,
        None,
    );
    assert!(matches!(conflict, Err(LearningError::Conflict(_))));

    let dismissed = datasets.dismiss(&sft.id).unwrap();
    assert_eq!(dismissed.state, "dismissed");

    // New feedback invalidates existing candidates as stale.
    record_feedback(
        &events,
        &attempts[1].attempt_id,
        2,
        "mostly_correct",
        None,
        None,
    )
    .unwrap();
    let stale_err = datasets.dismiss(&retrieval.id);
    assert!(matches!(stale_err, Err(LearningError::Conflict(_))));

    let history = codeberg_learning::learning::interaction_history(
        &events.read_events().unwrap(),
        &attempts[0].interaction_id,
    );
    let grades = codeberg_learning::learning::effective_feedback(&events.read_events().unwrap());
    let reextracted = extract_examples(
        &attempts[0].interaction_id,
        &history.attempts,
        &history.feedback,
        &grades,
    );
    assert!(!reextracted.is_empty());
}

#[tokio::test]
async fn evaluation_runner_scores_deterministic_retrieval_and_mock_llm_judge() {
    let temp = tempfile::tempdir().unwrap();
    let events = EventStore::new(temp.path().to_path_buf());
    let datasets = DatasetStore::new(events.clone());
    let evals = EvaluationStore::new(temp.path().to_path_buf());

    let attempts =
        record_session(&events, "chat-eval", &sample_messages(), &sample_repos()).unwrap();
    record_feedback(&events, &attempts[0].attempt_id, 3, "solved", None, None).unwrap();

    let candidates = datasets.extract(&attempts[0].interaction_id, None).unwrap();
    let retrieval = candidates
        .iter()
        .find(|e| e.kind == DatasetKind::Retrieval)
        .unwrap();

    let promoted = datasets
        .promote(
            &retrieval.id,
            DatasetBucket::Eval,
            Provenance::UserConfirmed,
            Some(json!({
                "files": ["backend/src/chunk.rs"],
                "repositories": ["repo"],
                "symbols": ["chunk_file"],
                "expected": "{\"file\":\"backend/src/chunk.rs\"}",
                "output_format": "json"
            })),
        )
        .unwrap();

    let judge: Arc<dyn LlmProvider> = Arc::new(StaticJudgeProvider::new(
        r#"{"choice":"all","rationale":"Matches expected file and context."}"#,
    ));
    let target = ModelTarget::new("openai", "gpt-5-mini");
    let config = EvaluationConfiguration {
        candidate: EvaluationModel {
            key: "cand".into(),
            model: "openai:gpt-5-mini".into(),
            effort: "medium".into(),
            context_window: 128_000,
        },
        judge: Some(EvaluationModel {
            key: "judge".into(),
            model: "openai:gpt-5-mini".into(),
            effort: "low".into(),
            context_window: 128_000,
        }),
    };

    let candidate_out = EvaluationCandidateOutput {
        output: json!("{\"file\":\"backend/src/chunk.rs\"}"),
        context: Some(vec!["backend/src/chunk.rs defines chunk_file".into()]),
        hits: vec![codeberg_learning::learning::eval_types::RetrievalHit {
            repo: Some("repo".into()),
            path: Some("backend/src/chunk.rs".into()),
            symbol: Some("chunk_file".into()),
        }],
        tool_calls: Some(2.0),
        retrieved_tokens: Some(120.0),
        latency_ms: Some(95.0),
        success: Some(true),
    };

    let report = evals
        .run_example(
            &promoted,
            config,
            sample_repos(),
            candidate_out,
            Some((&judge, &target)),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert!(is_valid_hex_id(&report.id, "evaluation-"));
    assert_eq!(report.status, "completed");
    assert_eq!(report.self_graded, Some(true));

    let scores = &report.report.as_ref().unwrap().results[0].scores;
    assert_eq!(
        scores
            .iter()
            .find(|s| s.name == "exact_match")
            .unwrap()
            .score,
        Some(1.0)
    );
    assert_eq!(
        scores
            .iter()
            .find(|s| s.name == "valid_json")
            .unwrap()
            .score,
        Some(1.0)
    );
    assert_eq!(
        scores
            .iter()
            .find(|s| s.name == "factuality")
            .unwrap()
            .score,
        Some(1.0)
    );
    assert_eq!(
        scores
            .iter()
            .find(|s| s.name == "faithfulness")
            .unwrap()
            .score,
        Some(1.0)
    );

    let retrieval_report = score_retrieval_runs(
        std::slice::from_ref(&promoted),
        &[RetrievalRun {
            eval_id: promoted.id.clone(),
            hits: vec![codeberg_learning::learning::eval_types::RetrievalHit {
                repo: Some("repo".into()),
                path: Some("backend/src/chunk.rs".into()),
                symbol: Some("chunk_file".into()),
            }],
            tool_calls: Some(2.0),
            retrieved_tokens: Some(120.0),
            latency_ms: Some(95.0),
            success: Some(true),
        }],
    );

    assert_eq!(retrieval_report.summary["recall_at_1"], Some(1.0));
    assert_eq!(retrieval_report.results[0].oracle_repo_hit, Some(true));
    assert_eq!(retrieval_report.results[0].oracle_symbol_hit, Some(true));

    let listed = evals.list_reports().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, report.id);
}

#[tokio::test]
async fn learning_runtime_enforces_pause_unknown_settings_and_knowledge_controller() {
    let temp = tempfile::tempdir().unwrap();
    let runtime = LearningRuntime::new(temp.path().to_path_buf())
        .with_env_enabled(true)
        .with_knowledge_controller(Arc::new(StubKnowledge));

    let err = runtime.update_settings(&json!({ "bogusKey": true }));
    assert!(matches!(err, Err(LearningError::InvalidInput(_))));

    runtime
        .update_settings(&json!({ "historyCapture": false }))
        .unwrap();

    let paused = runtime.submit_feedback(&FeedbackSubmission {
        conversation_id: "chat-1".into(),
        message_id: "a1".into(),
        rating: 3,
        label: "solved".into(),
        reason: None,
    });
    assert!(matches!(paused, Err(LearningError::Paused(_))));
    assert_eq!(paused.unwrap_err().http_status(), 409);

    let pack = runtime
        .knowledge_controller()
        .unwrap()
        .export_portable("markdown")
        .await
        .unwrap();
    assert_eq!(pack.extension, "md");
}
