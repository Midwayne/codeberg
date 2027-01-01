//! Learning domain: feedback, durable jobs, trajectory datasets, review, and evaluations.

pub mod attempt_types;
pub mod dataset;
pub mod dataset_dedup;
mod dataset_io;
pub mod dataset_types;
pub mod eval_metrics;
mod eval_runner;
pub mod eval_types;
pub mod evals;
pub mod events;
pub mod extract;
mod extract_negatives;
mod extract_util;
pub mod feedback;
pub mod judge;
pub mod queue;
mod queue_builders;
pub mod queue_policy;
mod queue_recovery;
mod queue_storage;
pub mod queue_types;
pub mod redact;
mod redact_patterns;
pub mod retrieval_metrics;
pub mod retrieval_types;
pub mod service;
mod session_capture;
pub mod settings_validate;
mod trajectory;
mod trajectory_results;
pub mod types;
pub mod worker;
mod worker_dispatch;
mod worker_dreaming;
mod worker_eval;
mod worker_knowledge;
mod worker_portable;
mod worker_profile;

pub use dataset::DatasetStore;
pub use dataset_types::{
    example_files, same_task_family, validate_review, Confidence, DatasetBucket, DatasetExample,
    DatasetKind, DatasetReview, Provenance, RepositoryRef, EXTRACTION_VERSION,
};
pub use eval_metrics::deterministic_output_scorers;
pub use eval_types::{
    AutomaticEvalReport, ComplexityBucket, EvalScore, EvaluationCandidateOutput,
    EvaluationCheckpoint, EvaluationConfiguration, EvaluationModel, EvaluationTask, OutputReport,
    OutputResult, OutputRun, RetrievalHit, RetrievalReport, RetrievalRun, RetrievalScore,
    ScoreSummary, ScorerInput,
};
pub use evals::EvaluationStore;
pub use events::{
    effective_feedback, interaction_history, interaction_revisions, source_revision, EventStore,
    InteractionHistory,
};
pub use extract::extract_examples;
pub use feedback::{
    conversation_feedback, feedback_for_message, record_feedback, record_session,
    record_session_with_parent, validate_feedback, FeedbackSubmission,
};
pub use judge::{judge_output_with_provider, JudgeChoice};
pub use queue::{DurableJobQueue, EnqueueOptions};
pub use queue_policy::is_job_enabled_by_settings;
pub use queue_types::{
    classify_failure, is_outage, is_transient_failure, learning_enabled_from_env, FailureCategory,
    JobKind, JobStatus, LearningJob, QueueCounts,
};
pub use redact::redact_secrets;
pub use retrieval_metrics::score_retrieval_runs;
pub use service::LearningRuntime;
pub use settings_validate::validate_settings_patch;
pub use types::{
    is_valid_hex_id, is_valid_session_id, now_rfc3339, stable_id, AttemptRecord, FeedbackRecord,
    LearningEvent, RepositoryVersion, RetrievedResult, ToolInvocation, TrajectoryStep,
    FEEDBACK_LABELS,
};
pub use worker::{
    FnModelResolver, LearningWorker, LearningWorkerConfig, WorkerModel, WorkerModelResolver,
};

use serde::{Deserialize, Serialize};

/// Scope for continuous learning dataset and evaluation storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningScope {
    pub project_id: String,
}
