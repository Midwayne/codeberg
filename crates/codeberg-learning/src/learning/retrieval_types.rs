//! Retrieval evaluation run, score, and complexity-bucket report types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::eval_types::EvalRepoCommit;

/// Retrieval hit submitted for retrieval metric evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetrievalHit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// Candidate retrieval run payload for one held-out retrieval example.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalRun {
    pub eval_id: String,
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

/// Per-example retrieval metrics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalScore {
    pub eval_id: String,
    pub source_interaction_id: String,
    pub repository_commits: Vec<EvalRepoCommit>,
    pub oracle_files: usize,
    pub oracle_repositories: usize,
    pub oracle_symbols: usize,
    pub dependency_hops: Option<usize>,
    pub recall_at_1: Option<f64>,
    pub recall_at_5: Option<f64>,
    pub recall_at_10: Option<f64>,
    pub oracle_repo_hit: Option<bool>,
    pub oracle_symbol_hit: Option<bool>,
    pub task_success: Option<f64>,
    pub tool_calls: Option<f64>,
    pub retrieved_tokens: Option<f64>,
    pub latency_ms: Option<f64>,
}

/// Complexity breakdown entry inside a retrieval report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComplexityBucket {
    pub count: usize,
    pub recall_at_5: Option<f64>,
    pub task_success: Option<f64>,
    pub tool_calls: Option<f64>,
}

/// Aggregated retrieval report matching `metrics/types.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalReport {
    pub evaluated: usize,
    pub missing: usize,
    pub results: Vec<RetrievalScore>,
    pub summary: BTreeMap<String, Option<f64>>,
    pub by_complexity: BTreeMap<String, ComplexityBucket>,
}
