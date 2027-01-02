//! Codebase study types, token budget parsing, and `LlmStudyRunner`.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_llm::{ContentBlock, LlmProvider, Message, ModelRequest, ModelTarget, SystemBlock};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::types::RepositoryVersion;

/// Environment variable overriding the output-token budget for codebase studies.
pub const CODEBASE_STUDY_TOKENS_ENV: &str = "CODEBERG_CODEBASE_STUDY_TOKENS";
pub const DEFAULT_STUDY_TOKENS: u32 = 16_384;

const STUDY_SYSTEM: &str = "You are studying a project codebase before questions arrive. \
Summarize architecture, key files, main flows, conventions, and gotchas using only verified facts.";

const STUDY_START: &str = "Write concise codebase notes in Markdown under Overview, Map, Flows, Conventions, and Gotchas.";

/// Lifecycle status stored in `codebase-learnings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodebaseStudyState {
    Idle,
    Studying,
    Ready,
    Failed,
}

/// Persisted `<learning_root>/codebase-learnings.json` record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodebaseLearningsRecord {
    pub status: CodebaseStudyState,
    pub updated_at: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub studied_at: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<RepositoryVersion>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Default for CodebaseLearningsRecord {
    fn default() -> Self {
        Self {
            status: CodebaseStudyState::Idle,
            updated_at: String::new(),
            studied_at: None,
            repositories: None,
            notes: None,
            files: None,
            output_tokens: None,
            model: None,
            error: None,
        }
    }
}

/// API status view augmenting `CodebaseLearningsRecord` with availability flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodebaseStudyStatus {
    #[serde(flatten)]
    pub record: CodebaseLearningsRecord,
    pub available: bool,
    pub active: bool,
}

/// Output produced by one codebase study run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodebaseStudyResult {
    pub notes: String,
    pub files: Vec<String>,
    pub output_tokens: u64,
    pub model: Option<String>,
}

/// Extensible runner abstraction executing one bounded read-only codebase study.
#[async_trait]
pub trait CodebaseStudyRunner: Send + Sync {
    async fn study(
        &self,
        budget_tokens: u32,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError>;
}

/// Default `CodebaseStudyRunner` backed by any `codeberg_llm::LlmProvider`.
pub struct LlmStudyRunner {
    provider: Arc<dyn LlmProvider>,
    target: ModelTarget,
}

impl LlmStudyRunner {
    pub fn new(provider: Arc<dyn LlmProvider>, target: ModelTarget) -> Self {
        Self { provider, target }
    }
}

#[async_trait]
impl CodebaseStudyRunner for LlmStudyRunner {
    async fn study(
        &self,
        budget_tokens: u32,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyResult, LearningError> {
        let request = ModelRequest {
            target: self.target.clone(),
            system: vec![SystemBlock::new(STUDY_SYSTEM)],
            messages: vec![Message::user_text(STUDY_START)],
            tools: Vec::new(),
            reasoning_effort: None,
            max_tokens: Some(budget_tokens),
            temperature: None,
            response_format: None,
            cache_control: None,
            prompt_cache_key: None,
        };

        let response = self.provider.generate(request, cancel).await?;
        let notes = response
            .content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                ContentBlock::Image { .. }
                | ContentBlock::Reasoning { .. }
                | ContentBlock::RedactedReasoning { .. }
                | ContentBlock::ToolCall { .. }
                | ContentBlock::ToolResult { .. } => None,
            })
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_owned();

        if notes.is_empty() {
            return Err(LearningError::InvalidInput(
                "The study finished without notes.".into(),
            ));
        }

        let output_tokens = response.usage.map_or(0, |usage| usage.output_tokens);

        Ok(CodebaseStudyResult {
            notes,
            files: Vec::new(),
            output_tokens,
            model: Some(format!("{}:{}", self.target.provider, self.target.model)),
        })
    }
}

/// Parses `CODEBERG_CODEBASE_STUDY_TOKENS`, falling back to `DEFAULT_STUDY_TOKENS`.
pub fn study_token_budget() -> u32 {
    std::env::var(CODEBASE_STUDY_TOKENS_ENV)
        .ok()
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_STUDY_TOKENS)
}
