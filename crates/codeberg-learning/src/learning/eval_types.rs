//! Evaluation task, report, and output scorer types matching `local_views::learning::evaluations`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::RepositoryVersion;

pub use super::retrieval_types::{
    ComplexityBucket, RetrievalHit, RetrievalReport, RetrievalRun, RetrievalScore,
};

/// Model specification recorded in an evaluation configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluationModel {
    pub key: String,
    pub model: String,
    pub effort: String,
    pub context_window: u32,
}

/// Candidate and optional judge model pair for an evaluation run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationConfiguration {
    pub candidate: EvaluationModel,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge: Option<EvaluationModel>,
}

/// Immutable task specification stored at `evaluations/tasks/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationTask {
    pub id: String,
    pub harness_version: u8,
    pub example_id: String,
    pub source_revision: String,
    pub configuration: EvaluationConfiguration,
    pub repositories: Vec<RepositoryVersion>,
}

/// Single named metric score in `[0.0, 1.0]` or `None` when skipped/errored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalScore {
    pub name: String,
    pub score: Option<f64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Input passed to each deterministic or LLM-judge output scorer.
#[derive(Debug, Clone)]
pub struct ScorerInput {
    pub input: String,
    pub output: Value,
    pub expected: Option<Value>,
    pub context: Option<Vec<String>>,
    pub output_format: Option<String>,
}

/// Candidate answer and retrieval payload for one held-out example.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputRun {
    pub eval_id: String,
    pub output: Value,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<String>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Summary statistics for one scorer across evaluated examples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreSummary {
    pub mean: Option<f64>,
    pub scored: usize,
    pub skipped: usize,
    pub errors: usize,
}

/// Repository commit reference embedded in evaluation results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalRepoCommit {
    pub name: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// Per-example output evaluation result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputResult {
    pub eval_id: String,
    pub source_interaction_id: String,
    pub source_revision: String,
    pub repository_commits: Vec<EvalRepoCommit>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,

    pub scores: Vec<EvalScore>,
}

/// Aggregated output scoring report matching `evaluation/types.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputReport {
    pub version: u8,
    pub total: usize,
    pub evaluated: usize,
    pub missing: Vec<String>,
    pub results: Vec<OutputResult>,
    pub summary: BTreeMap<String, ScoreSummary>,
}

/// Combined candidate output checkpointed under `evaluations/runs/<id>.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationCandidateOutput {
    pub output: Value,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<String>>,

    #[serde(default)]
    pub hits: Vec<RetrievalHit>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<f64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieved_tokens: Option<f64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<f64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
}

/// Checkpoint persisted at `evaluations/runs/<id>.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationCheckpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<EvaluationCandidateOutput>,

    #[serde(default)]
    pub scores: Vec<EvalScore>,
}

/// Persisted automatic evaluation report stored at `evaluations/reports/<id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomaticEvalReport {
    pub id: String,
    pub harness_version: u8,
    pub example_id: String,
    pub source_revision: String,
    pub configuration: EvaluationConfiguration,
    pub repositories: Vec<RepositoryVersion>,
    pub updated_at: String,
    pub status: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<OutputReport>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<RetrievalReport>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_graded: Option<bool>,
}
