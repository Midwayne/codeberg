//! Knowledge extraction prompt assembly and response schema types.

use codeberg_llm::demo_prompts::EXTRACTION_SYSTEM as DEMO_EXTRACTION_PREFIX;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::LearningError;
use crate::knowledge::extract_claims::validate_upsert_fields;
use crate::knowledge::redact::redact_json;
use crate::knowledge::types::{
    KnowledgeArtifact, KnowledgeCategory, KnowledgeConfidence, KnowledgeStatus, RepositoryVersion,
};
use crate::settings::LearningSettings;

pub use crate::knowledge::extract_json::parse_model_json;

/// Source excerpt supplied to the extractor and verified against quoted claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceObservation {
    pub repo: String,
    pub path: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt_start_line: Option<u64>,

    #[serde(default)]
    pub truncated: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

/// Input payload handed to `KnowledgeExtractor::extract`.
#[derive(Debug, Clone)]
pub struct ExtractionInput {
    pub refresh: bool,
    pub interaction_id: String,
    pub source_revision: String,
    pub attempt_id: String,
    pub user_query: String,
    pub answer: String,
    pub feedback_label: Option<String>,
    pub feedback_reason: Option<String>,
    pub repositories: Vec<RepositoryVersion>,
    pub existing_artifacts: Vec<KnowledgeArtifact>,
    pub observations: Vec<SourceObservation>,
}

/// Extraction action (`"create"` / `"update"` accepted as aliases for `"upsert"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionAction {
    None,
    Upsert,
}

impl<'de> Deserialize<'de> for ExtractionAction {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;

        match raw.as_str() {
            "none" => Ok(Self::None),
            "upsert" | "create" | "update" => Ok(Self::Upsert),
            other => Err(serde::de::Error::custom(format!(
                "invalid extraction action: {other}"
            ))),
        }
    }
}

/// Parsed JSON decision emitted by the extraction model.
#[derive(Debug, Clone, Deserialize)]
pub struct ExtractionResponse {
    pub action: ExtractionAction,

    #[serde(default)]
    pub reason: Option<String>,

    #[serde(default)]
    pub category: Option<KnowledgeCategory>,

    #[serde(default)]
    pub slug: Option<String>,

    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub confidence: Option<KnowledgeConfidence>,

    #[serde(default)]
    pub status: Option<KnowledgeStatus>,

    #[serde(default)]
    pub claims: Option<Value>,
}

/// Builds the extraction system prompt prefixed verbatim for `DemoProvider` compatibility.
pub fn build_extraction_system(settings: &LearningSettings, portable_active: bool) -> String {
    let enabled_categories: Vec<&str> = KnowledgeCategory::SOURCE
        .into_iter()
        .filter(|cat| cat.is_enabled(&settings.categories))
        .map(KnowledgeCategory::as_str)
        .collect();

    let portable_note = if portable_active {
        "\nWhen sharing is active, keep statements self-contained without speculative prose."
    } else {
        ""
    };

    format!(
        "{DEMO_EXTRACTION_PREFIX}\n\n\
         Input is JSON with mode (extract|refresh), authoritative_attempt, existing_artifacts, and current_source_observations.\n\
         Return exactly one JSON object without markdown fences:\n\
         {{\"action\":\"none\",\"reason\":\"...\"}}\n\
         or\n\
         {{\"action\":\"upsert\",\"reason\":\"...\",\"category\":\"services|flows|concepts|debugging\",\"slug\":\"lowercase-kebab-case\",\"title\":\"...\",\"confidence\":\"low|medium|high\",\"status\":\"active|needs_verification\",\"claims\":[{{\"statement\":\"...\",\"evidence\":[{{\"repo\":\"repo\",\"path\":\"src/file.rs\",\"quote\":\"exact quote >= 6 chars\"}}]}}]}}\n\
         Only use these enabled categories: {}. Return action none for other categories.{portable_note}",
        enabled_categories.join(", ")
    )
}

/// Serializes redacted extraction input for the user prompt message.
pub fn build_extraction_prompt(input: &ExtractionInput) -> String {
    let observations_json = serde_json::to_value(&input.observations).unwrap_or(Value::Null);

    json!({
        "mode": if input.refresh { "refresh" } else { "extract" },
        "authoritative_attempt_id": input.attempt_id,
        "authoritative_attempt": {
            "user_query": input.user_query,
            "answer": input.answer,
            "feedback": input.feedback_label.as_ref().map(|label| json!({
                "label": label,
                "reason": input.feedback_reason,
            })),
            "repositories": input.repositories,
        },
        "existing_artifacts": input.existing_artifacts,
        "current_source_observations": redact_json(&observations_json),
    })
    .to_string()
}

/// Parses and structurally validates an extraction model response.
pub fn parse_extraction_response(raw: &str) -> Result<ExtractionResponse, LearningError> {
    let value = parse_model_json(raw, "knowledge extractor")?;
    let response: ExtractionResponse = serde_json::from_value(value).map_err(|err| {
        LearningError::InvalidInput(format!(
            "knowledge extractor response failed schema validation: {err}"
        ))
    })?;

    if response.action == ExtractionAction::Upsert {
        validate_upsert_fields(&response)?;
    }

    Ok(response)
}
