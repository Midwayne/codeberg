//! Auxiliary single-shot tasks (`title`, `theme`, `generate`) matching `agent/src/execution/tasks.ts`.

pub mod generate;
pub mod theme;
mod theme_parse;
pub mod theme_prompt;
mod theme_prompt_parts;
pub mod title;
mod title_parse;

use async_trait::async_trait;
use codeberg_llm::{LlmError, LlmProvider, TokenUsage};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::stream_v1::UiStreamChunk;

pub use generate::{run_generate_task, GenerateTask};
pub use theme::{
    run_theme_task, theme_from_reply, ThemeRequest, ThemeTask, MAX_BASE_CHARS, MAX_THEME_PROMPT,
    THEME_OUTPUT_TOKENS,
};
pub use theme_prompt::{theme_prompt, theme_system_prompt};
pub use title::{
    is_short_question, run_title_task, short_question_title, title_from_reply, title_from_text,
    title_transcript, TitleMessage, TitleTask, TITLE_OUTPUT_TOKENS, TITLE_TRANSCRIPT_CHARS,
};

/// Errors returned by auxiliary single-shot tasks.
#[derive(Debug, Error)]
pub enum TaskError {
    #[error("invalid task request: {0}")]
    InvalidRequest(String),

    #[error("The chat model did not return a theme. Try again or reword the description.")]
    InvalidThemeReply,

    #[error("llm error: {0}")]
    Llm(#[from] LlmError),
}

impl TaskError {
    /// Stable machine-readable error code surfaced to callers and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_task_request",
            Self::InvalidThemeReply => "invalid_theme_reply",
            Self::Llm(err) => err.code(),
        }
    }
}

/// Token usage reported after an auxiliary task call finishes.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskUsage {
    pub model_spec: String,
    pub usage: TokenUsage,
    pub cost_usd: Option<f64>,
}

/// Sink receiving `UiStreamChunk` output and usage callbacks from an auxiliary task.
#[async_trait]
pub trait TaskEmitter: Send + Sync {
    async fn emit(&self, chunk: UiStreamChunk);

    async fn on_usage(&self, _usage: TaskUsage) {}
}

/// Simple `TaskEmitter` forwarding chunks to a bounded `tokio::sync::mpsc::Sender`.
pub struct ChannelTaskEmitter {
    tx: mpsc::Sender<UiStreamChunk>,
}

impl ChannelTaskEmitter {
    pub fn new(tx: mpsc::Sender<UiStreamChunk>) -> Self {
        Self { tx }
    }
}

#[async_trait]
impl TaskEmitter for ChannelTaskEmitter {
    async fn emit(&self, chunk: UiStreamChunk) {
        let _ = self.tx.send(chunk).await;
    }
}

/// Auxiliary single-shot task dispatched via `execute_task`.
#[derive(Debug, Clone)]
pub enum AuxiliaryTask {
    Title(TitleTask),
    Theme(ThemeTask),
    Generate(GenerateTask),
}

/// Output returned by `execute_task`.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskOutput {
    Title(Option<String>),
    Theme(serde_json::Value),
    Generate(String),
}

/// Executes any auxiliary task (`title`, `theme`, or `generate`).
pub async fn execute_task(
    task: &AuxiliaryTask,
    provider: &dyn LlmProvider,
    emitter: &dyn TaskEmitter,
    cancel: CancellationToken,
) -> Result<TaskOutput, TaskError> {
    match task {
        AuxiliaryTask::Title(inner) => Ok(TaskOutput::Title(
            run_title_task(inner, provider, emitter, cancel).await?,
        )),
        AuxiliaryTask::Theme(inner) => Ok(TaskOutput::Theme(
            run_theme_task(inner, provider, emitter, cancel).await?,
        )),
        AuxiliaryTask::Generate(inner) => Ok(TaskOutput::Generate(
            run_generate_task(inner, provider, emitter, cancel).await?,
        )),
    }
}
