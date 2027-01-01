//! Shared request, question, attachment, and answer types for the decision router.

use codeberg_llm::TokenUsage;
use serde::{Deserialize, Serialize};

pub use super::errors::DecisionError;

/// Supported judgment types matching `agent/src/core/decisions/types.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionQuestionType {
    Predicate,
    Choice,
    Score,
}

/// Candidate value for a `choice` decision question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionChoice {
    pub value: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Single independent judgment requested from a decision model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionQuestion {
    pub name: String,

    #[serde(rename = "type")]
    pub kind: DecisionQuestionType,

    pub instructions: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<DecisionChoice>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levels: Option<Vec<String>>,
}

/// Repository-relative file attachment read exclusively as evidence for the decision model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionFile {
    pub repo: String,
    pub path: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u64>,
}

/// Metadata summary returned to the caller instead of raw file contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionFileSummary {
    pub repo: String,
    pub path: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,

    pub start_line: u64,
    pub end_line: u64,
    pub total_lines: u64,
    pub characters: usize,
    pub truncated: bool,
}

/// Validated request sent to a decision model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRequest {
    pub state: String,
    pub questions: Vec<DecisionQuestion>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

/// Raw tool input accepted by `ask_decision_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionToolInput {
    pub state: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<DecisionQuestion>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<DecisionFile>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_schema: Option<serde_json::Value>,
}

/// One normalized probability entry inside a choice or score distribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionDistributionEntry {
    pub value: serde_json::Value,
    pub probability: f64,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Validated answer returned for one decision question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum DecisionAnswer {
    Predicate {
        name: String,
        probability: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
    },
    Choice {
        name: String,
        choice: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        probabilities: Option<Vec<DecisionDistributionEntry>>,
    },
    Score {
        name: String,
        score: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        probabilities: Option<Vec<DecisionDistributionEntry>>,
    },
    Refusal {
        name: String,
    },
}

impl DecisionAnswer {
    /// Returns the question name this answer corresponds to.
    pub fn name(&self) -> &str {
        match self {
            Self::Predicate { name, .. }
            | Self::Choice { name, .. }
            | Self::Score { name, .. }
            | Self::Refusal { name } => name.as_str(),
        }
    }
}

/// Provider-level result before attaching cache status and file summaries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionResult {
    pub answers: Vec<DecisionAnswer>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
}

/// Full result returned by `DecisionRouter` and `ask_decision_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionToolResult {
    pub model: String,
    pub answers: Vec<DecisionAnswer>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,

    pub cached: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<DecisionFileSummary>>,
}
