//! Dreaming consolidation report and receipt types.

use serde::{Deserialize, Serialize};

use crate::knowledge::types::KnowledgeArtifact;

/// Action a user can take on a dreaming consolidation report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DreamingDecision {
    Apply,
    Undo,
    Dismiss,
}

impl DreamingDecision {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "apply" => Some(Self::Apply),
            "undo" => Some(Self::Undo),
            "dismiss" => Some(Self::Dismiss),
            _ => None,
        }
    }
}

/// Lifecycle state of a dreaming consolidation report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DreamingStatus {
    Proposed,
    Applied,
    Undone,
    Dismissed,
}

/// Single proposed artifact replacement inside a dreaming report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DreamingChange {
    pub before: KnowledgeArtifact,
    pub after: KnowledgeArtifact,
    pub reason: String,
}

/// Recorded decision entry appended to a report's immutable receipt trail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DreamingDecisionEntry {
    pub action: DreamingDecision,
    pub timestamp: String,
}

/// Whole-record input revision recorded when a report was generated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DreamingInputRef {
    pub id: String,
    pub fingerprint: String,
}

/// Persisted consolidation report stored at `dreaming/dream-*.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DreamingReport {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    pub summary: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<DreamingInputRef>>,

    #[serde(default)]
    pub considered: usize,

    #[serde(default)]
    pub omitted: usize,

    #[serde(default)]
    pub changes: Vec<DreamingChange>,

    pub status: DreamingStatus,

    #[serde(default)]
    pub decisions: Vec<DreamingDecisionEntry>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_effect: Option<bool>,
}

/// Decision receipt saved immutably at `dreaming/<id>/0000000N.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DreamingReceipt {
    pub status: DreamingStatus,
    pub decisions: Vec<DreamingDecisionEntry>,
}
