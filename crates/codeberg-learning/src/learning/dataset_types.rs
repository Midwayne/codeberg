//! Dataset record types and review validation matching `local_views::learning::review`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::LearningError;

use super::types::FeedbackRecord;

pub use super::dataset_dedup::{example_files, same_task_family};

/// Extraction schema version matching `local_views::learning::events::EXTRACTION_VERSION`.
pub const EXTRACTION_VERSION: u64 = 2;

/// Dataset example kind stored inside `<learning_root>/datasets/<bucket>/<id>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetKind {
    Retrieval,
    Sft,
    Preferences,
    Rlvr,
    HardNegatives,
    HardNegativeCandidates,
}

impl DatasetKind {
    /// Returns the snake_case string persisted in JSON and used in `stable_id`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Retrieval => "retrieval",
            Self::Sft => "sft",
            Self::Preferences => "preferences",
            Self::Rlvr => "rlvr",
            Self::HardNegatives => "hard_negatives",
            Self::HardNegativeCandidates => "hard_negative_candidates",
        }
    }
}

/// On-disk dataset bucket directory name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetBucket {
    Candidates,
    Training,
    Eval,
    Dismissed,
}

impl DatasetBucket {
    /// Returns the directory name under `<learning_root>/datasets/`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Candidates => "candidates",
            Self::Training => "training",
            Self::Eval => "eval",
            Self::Dismissed => "dismissed",
        }
    }
}

/// Evidence provenance recorded on candidates and reviewed examples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    UserConfirmed,
    Tests,
    Compiler,
    StaticAnalysis,
    DependencyGraph,
    RepositoryStructure,
    AgentInferred,
    AnswerReferenced,
}

impl Provenance {
    /// Returns true for sources independent of the agent's own answer.
    pub fn is_verified(self) -> bool {
        matches!(
            self,
            Self::UserConfirmed
                | Self::Tests
                | Self::Compiler
                | Self::StaticAnalysis
                | Self::DependencyGraph
                | Self::RepositoryStructure
        )
    }
}

/// Verification confidence label matching `datasets/records.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Unverified,
    Confirmed,
    Verified,
}

/// Repository reference embedded in a dataset example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryRef {
    pub name: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// Human review decision metadata persisted on promoted or dismissed examples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetReview {
    pub provenance: Provenance,
    pub timestamp: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle: Option<Value>,
}

/// Persisted dataset example matching `local_views::learning::review` and `datasets/records.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetExample {
    pub id: String,
    pub kind: DatasetKind,
    pub state: String,
    pub source_interaction_id: String,
    pub extraction_version: u64,
    pub source_revision: String,
    pub extracted_at: String,
    pub query: String,
    pub repositories: Vec<RepositoryRef>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_versions: Option<BTreeMap<String, String>>,

    pub feedback: Vec<FeedbackRecord>,
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub payload: Value,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<DatasetReview>,
}

/// Validates a promotion review decision and optional oracle payload.
pub fn validate_review(
    example: &DatasetExample,
    split: DatasetBucket,
    provenance: Provenance,
    oracle: Option<&Value>,
) -> Result<(), LearningError> {
    if split == DatasetBucket::Eval {
        let Some(oracle_obj) = oracle.and_then(Value::as_object) else {
            return Err(LearningError::InvalidInput(
                "eval requires reviewed oracle and independent provenance".into(),
            ));
        };

        if oracle_obj.is_empty() || !provenance.is_verified() {
            return Err(LearningError::InvalidInput(
                "eval requires reviewed oracle and independent provenance".into(),
            ));
        }

        if example.kind == DatasetKind::Retrieval {
            let has_target = ["files", "symbols", "repositories", "dependency_path"]
                .iter()
                .any(|field| {
                    oracle_obj
                        .get(*field)
                        .and_then(Value::as_array)
                        .is_some_and(|arr| !arr.is_empty())
                });

            if !has_target {
                return Err(LearningError::InvalidInput(
                    "retrieval eval requires at least one reviewed repository, file, symbol or dependency path".into(),
                ));
            }
        }
    }

    if split == DatasetBucket::Training && example.kind == DatasetKind::HardNegativeCandidates {
        let has_negatives = oracle
            .and_then(|o| o.get("verified_negatives"))
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty());

        if !has_negatives {
            return Err(LearningError::InvalidInput(
                "ambiguous negatives require reviewed negative paths before training".into(),
            ));
        }
    }

    Ok(())
}
