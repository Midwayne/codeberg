//! Codebase study orchestrator persisting `<root>/codebase-learnings.json`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::io::{read_json_optional, write_json_atomic};
use crate::knowledge::freshness::capture_repositories;
use crate::knowledge::redact::redact_error;
use crate::settings::read_settings;

pub use crate::knowledge::study_types::{
    study_token_budget, CodebaseLearningsRecord, CodebaseStudyResult, CodebaseStudyRunner,
    CodebaseStudyState, CodebaseStudyStatus, LlmStudyRunner, CODEBASE_STUDY_TOKENS_ENV,
    DEFAULT_STUDY_TOKENS,
};

const MAX_STUDY_CONTEXT_CHARS: usize = 24_000;
const STUDY_FILE: &str = "codebase-learnings.json";

/// Orchestrates codebase study persistence, budget enforcement, and redacted errors.
pub struct CodebaseStudyService {
    root: PathBuf,
    roots: Vec<PathBuf>,
    runner: Option<Arc<dyn CodebaseStudyRunner>>,
    studying: Arc<Mutex<bool>>,
}

impl CodebaseStudyService {
    pub fn new(
        root: impl Into<PathBuf>,
        roots: Vec<PathBuf>,
        runner: Option<Arc<dyn CodebaseStudyRunner>>,
    ) -> Self {
        Self {
            root: root.into(),
            roots,
            runner,
            studying: Arc::new(Mutex::new(false)),
        }
    }

    pub fn available(&self) -> bool {
        self.runner.is_some()
    }

    /// Reads the latest status, settling orphaned `studying` states and redacting errors.
    pub async fn status(&self) -> Result<CodebaseStudyStatus, LearningError> {
        let settings = read_settings(&self.root)?;
        let active = settings.enabled && settings.codebase_learnings;
        let mut record = self.read_record()?;

        if !*self.studying.lock().await && record.status == CodebaseStudyState::Studying {
            record.status = settled_state(&record);
        }

        if let Some(error) = &record.error {
            record.error = Some(redact_error(error));
        }

        Ok(CodebaseStudyStatus {
            record,
            available: self.available(),
            active,
        })
    }

    /// Runs one study pass now, updating status transitions and preserving prior notes on failure.
    pub async fn run_study(
        &self,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyStatus, LearningError> {
        let Some(runner) = &self.runner else {
            return Err(LearningError::Conflict(
                "Codebase studies need a configured model.".into(),
            ));
        };

        let settings = read_settings(&self.root)?;

        if !settings.enabled || !settings.codebase_learnings {
            return Err(LearningError::Conflict(
                "Turn on Codebase learnings first.".into(),
            ));
        }

        let previous = self.read_record()?;
        *self.studying.lock().await = true;

        let mut studying_record = previous.clone();
        studying_record.status = CodebaseStudyState::Studying;
        studying_record.updated_at = Utc::now().to_rfc3339();
        studying_record.error = None;
        self.write_record(&studying_record)?;

        let budget = study_token_budget();
        let repositories = capture_repositories(&self.roots).await;
        let outcome = runner.study(budget, cancel.clone()).await;

        *self.studying.lock().await = false;

        match outcome {
            Ok(result) if !cancel.is_cancelled() => {
                let now = Utc::now().to_rfc3339();
                self.write_record(&CodebaseLearningsRecord {
                    status: CodebaseStudyState::Ready,
                    updated_at: now.clone(),
                    studied_at: Some(now),
                    repositories: Some(repositories),
                    notes: Some(result.notes),
                    files: Some(result.files),
                    output_tokens: Some(result.output_tokens),
                    model: result.model,
                    error: None,
                })?;
            }
            Ok(_) | Err(LearningError::Cancelled) => {
                let mut restored = previous;
                restored.status = settled_state(&restored);
                self.write_record(&restored)?;
            }
            Err(err) => {
                let mut failed = previous;
                failed.status = CodebaseStudyState::Failed;
                failed.updated_at = Utc::now().to_rfc3339();
                failed.error = Some(redact_error(&err.to_string()));
                self.write_record(&failed)?;
            }
        }

        self.status().await
    }

    /// Formats saved notes for chat prompt context when enabled and populated.
    pub fn context(&self) -> Result<String, LearningError> {
        let settings = read_settings(&self.root)?;

        if !settings.enabled || !settings.codebase_learnings {
            return Ok(String::new());
        }

        let record = self.read_record()?;
        let Some(notes) = record.notes.as_deref().filter(|text| !text.is_empty()) else {
            return Ok(String::new());
        };

        let commits = record
            .repositories
            .unwrap_or_default()
            .into_iter()
            .map(|repo| {
                let short: String = repo
                    .commit
                    .unwrap_or_else(|| "unknown".to_owned())
                    .chars()
                    .take(12)
                    .collect();
                format!("{}@{short}", repo.path)
            })
            .collect::<Vec<_>>()
            .join(", ");

        let clipped = if notes.chars().count() > MAX_STUDY_CONTEXT_CHARS {
            let head: String = notes.chars().take(MAX_STUDY_CONTEXT_CHARS).collect();
            format!("{head}\n[notes cut]")
        } else {
            notes.to_owned()
        };

        Ok(format!(
            "<codebase_learnings studied_at=\"{}\" code=\"{commits}\">\n\
             Notes from a background study of this project directory. They may be out of date:\n\
             use them to know where to look, and verify details in current code.\n\n\
             {clipped}\n\
             </codebase_learnings>",
            record.studied_at.unwrap_or_default()
        ))
    }

    fn read_record(&self) -> Result<CodebaseLearningsRecord, LearningError> {
        Ok(read_json_optional(&self.root, Path::new(STUDY_FILE))?.unwrap_or_default())
    }

    fn write_record(&self, record: &CodebaseLearningsRecord) -> Result<(), LearningError> {
        write_json_atomic(&self.root, Path::new(STUDY_FILE), record)
    }
}

fn settled_state(record: &CodebaseLearningsRecord) -> CodebaseStudyState {
    if record.status != CodebaseStudyState::Studying {
        return record.status;
    }

    if record.notes.as_deref().is_some_and(|n| !n.is_empty()) {
        CodebaseStudyState::Ready
    } else {
        CodebaseStudyState::Idle
    }
}
