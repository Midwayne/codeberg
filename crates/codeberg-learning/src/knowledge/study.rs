//! Codebase study orchestrator persisting `<root>/codebase-learnings.json`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use chrono::Utc;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::io::{read_bytes_optional, write_json_atomic};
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

struct ActiveStudy {
    seq: u64,
    cancel: CancellationToken,
}

/// Orchestrates codebase study persistence, budget enforcement, cancellation, and redacted errors.
pub struct CodebaseStudyService {
    root: PathBuf,
    roots: Vec<PathBuf>,
    runner: Option<Arc<dyn CodebaseStudyRunner>>,
    has_model_check: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    active: Arc<StdMutex<Option<ActiveStudy>>>,
    next_seq: Arc<AtomicU64>,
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
            has_model_check: None,
            active: Arc::new(StdMutex::new(None)),
            next_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Supplies a dynamic predicate reporting whether a learning model is currently configured.
    pub fn with_learning_model_check(mut self, check: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.has_model_check = Some(check);
        self
    }

    pub fn available(&self) -> bool {
        self.runner.is_some() && self.has_model_check.as_ref().is_none_or(|c| c())
    }

    pub fn is_studying(&self) -> bool {
        self.active.lock().is_ok_and(|guard| guard.is_some())
    }

    /// Cancels any active study pass immediately (safe to call on opt-out or shutdown).
    pub fn cancel_study(&self) {
        if let Ok(mut guard) = self.active.lock() {
            if let Some(active) = guard.take() {
                active.cancel.cancel();
            }
        }
    }

    /// Reads the latest status, settling orphaned `studying` states and redacting errors.
    pub async fn status(&self) -> Result<CodebaseStudyStatus, LearningError> {
        let settings = read_settings(&self.root)?;
        let active = settings.enabled && settings.codebase_learnings;
        let mut record = read_study_record(&self.root)?;

        if !self.is_studying() && record.status == CodebaseStudyState::Studying {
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

    /// Starts a study pass in the background and returns immediately with `status: Studying`.
    ///
    /// If a study pass is already active, returns the current status without starting a second run.
    pub async fn start_study_background(&self) -> Result<CodebaseStudyStatus, LearningError> {
        let runner = self.validate_ready()?;

        let Some((seq, cancel, previous, studying_record)) =
            self.begin_study(CancellationToken::new())?
        else {
            return self.status().await;
        };

        let root = self.root.clone();
        let roots = self.roots.clone();
        let active = Arc::clone(&self.active);
        let next_seq = Arc::clone(&self.next_seq);

        tokio::spawn(async move {
            let _ =
                finish_study(root, roots, runner, active, next_seq, seq, cancel, previous).await;
        });

        Ok(CodebaseStudyStatus {
            record: studying_record,
            available: true,
            active: true,
        })
    }

    /// Runs one study pass to completion, preserving prior notes on cancellation or failure.
    pub async fn run_study(
        &self,
        cancel: CancellationToken,
    ) -> Result<CodebaseStudyStatus, LearningError> {
        let runner = self.validate_ready()?;

        let Some((seq, linked_cancel, previous, _)) = self.begin_study(cancel.child_token())?
        else {
            return self.status().await;
        };

        finish_study(
            self.root.clone(),
            self.roots.clone(),
            runner,
            Arc::clone(&self.active),
            Arc::clone(&self.next_seq),
            seq,
            linked_cancel,
            previous,
        )
        .await?;

        self.status().await
    }

    /// Formats saved notes for chat prompt context when enabled and populated.
    pub fn context(&self) -> Result<String, LearningError> {
        let settings = read_settings(&self.root)?;

        if !settings.enabled || !settings.codebase_learnings {
            return Ok(String::new());
        }

        let record = read_study_record(&self.root)?;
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

    fn validate_ready(&self) -> Result<Arc<dyn CodebaseStudyRunner>, LearningError> {
        let Some(runner) = self.runner.as_ref().filter(|_| self.available()) else {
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

        Ok(Arc::clone(runner))
    }

    fn begin_study(
        &self,
        cancel: CancellationToken,
    ) -> Result<
        Option<(
            u64,
            CancellationToken,
            CodebaseLearningsRecord,
            CodebaseLearningsRecord,
        )>,
        LearningError,
    > {
        let mut guard = self
            .active
            .lock()
            .map_err(|_| LearningError::Storage("codebase study lock poisoned".into()))?;

        if guard.is_some() {
            return Ok(None);
        }

        let previous = read_study_record(&self.root)?;
        let mut studying_record = previous.clone();
        studying_record.status = CodebaseStudyState::Studying;
        studying_record.updated_at = Utc::now().to_rfc3339();
        studying_record.error = None;
        write_study_record(&self.root, &studying_record)?;

        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel) + 1;
        *guard = Some(ActiveStudy {
            seq,
            cancel: cancel.clone(),
        });

        Ok(Some((seq, cancel, previous, studying_record)))
    }
}

#[allow(clippy::too_many_arguments)]
async fn finish_study(
    root: PathBuf,
    roots: Vec<PathBuf>,
    runner: Arc<dyn CodebaseStudyRunner>,
    active: Arc<StdMutex<Option<ActiveStudy>>>,
    next_seq: Arc<AtomicU64>,
    seq: u64,
    cancel: CancellationToken,
    previous: CodebaseLearningsRecord,
) -> Result<(), LearningError> {
    let budget = study_token_budget();
    let repositories = capture_repositories(&roots).await;
    let outcome = runner.study(budget, cancel.clone()).await;

    let mut guard = active
        .lock()
        .map_err(|_| LearningError::Storage("codebase study lock poisoned".into()))?;

    if guard.as_ref().is_some_and(|entry| entry.seq == seq) {
        *guard = None;
    }

    if next_seq.load(Ordering::Acquire) != seq {
        return Ok(());
    }

    match outcome {
        Ok(result) if !cancel.is_cancelled() => {
            let now = Utc::now().to_rfc3339();
            write_study_record(
                &root,
                &CodebaseLearningsRecord {
                    status: CodebaseStudyState::Ready,
                    updated_at: now.clone(),
                    studied_at: Some(now),
                    repositories: Some(repositories),
                    notes: Some(result.notes),
                    files: Some(result.files),
                    output_tokens: Some(result.output_tokens),
                    model: result.model,
                    error: None,
                },
            )?;
        }
        Ok(_) | Err(LearningError::Cancelled) => {
            let mut restored = previous;
            restored.status = settled_state(&restored);
            write_study_record(&root, &restored)?;
        }
        Err(err) => {
            let mut failed = previous;
            failed.status = CodebaseStudyState::Failed;
            failed.updated_at = Utc::now().to_rfc3339();
            failed.error = Some(redact_error(&err.to_string()));
            write_study_record(&root, &failed)?;
        }
    }

    Ok(())
}

fn read_study_record(root: &Path) -> Result<CodebaseLearningsRecord, LearningError> {
    let Some(bytes) = read_bytes_optional(root, Path::new(STUDY_FILE))? else {
        return Ok(CodebaseLearningsRecord::default());
    };

    Ok(serde_json::from_slice(&bytes).unwrap_or_default())
}

fn write_study_record(root: &Path, record: &CodebaseLearningsRecord) -> Result<(), LearningError> {
    write_json_atomic(root, Path::new(STUDY_FILE), record)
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
