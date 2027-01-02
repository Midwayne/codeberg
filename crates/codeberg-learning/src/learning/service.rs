//! High-level `LearningRuntime` facade coordinating settings, feedback, queue, datasets, and evals.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use codeberg_llm::{LlmProvider, ModelTarget};
use serde_json::{json, Value};

use crate::error::LearningError;
use crate::knowledge::{KnowledgeStore, PortableStore};
use crate::settings::{apply_settings_patch, read_settings, write_settings, LearningSettings};
use crate::traits::KnowledgeController;

use super::dataset::DatasetStore;
use super::dataset_types::{DatasetBucket, Provenance};
use super::evals::EvaluationStore;
use super::events::{interaction_history, EventStore};
use super::feedback::{
    conversation_feedback, feedback_for_message, record_session_with_parent, FeedbackSubmission,
};
use super::queue::{DurableJobQueue, EnqueueOptions};
use super::queue_types::{learning_enabled_from_env, JobKind};
use super::settings_validate::validate_settings_patch;
use super::types::{FeedbackRecord, RepositoryVersion};

/// Per-project Learning runtime owning feedback, queue, dataset, and evaluation stores.
#[derive(Clone)]
pub struct LearningRuntime {
    root: PathBuf,
    pub events: EventStore,
    pub queue: DurableJobQueue,
    pub datasets: DatasetStore,
    pub evals: EvaluationStore,
    knowledge: Option<Arc<dyn KnowledgeController>>,
    judge: Option<(Arc<dyn LlmProvider>, ModelTarget)>,
    env_enabled: bool,
}

impl LearningRuntime {
    /// Constructs a runtime rooted at `learning_root` honoring `CODEBERG_LEARNING_USE`.
    pub fn new(learning_root: PathBuf) -> Self {
        let events = EventStore::new(learning_root.clone());
        let queue = DurableJobQueue::new(learning_root.clone());
        let datasets = DatasetStore::new(events.clone());
        let evals = EvaluationStore::new(learning_root.clone());

        Self {
            root: learning_root,
            events,
            queue,
            datasets,
            evals,
            knowledge: None,
            judge: None,
            env_enabled: learning_enabled_from_env(),
        }
    }

    /// Attaches an optional Knowledge controller (`M6-a`) for codebase/dreaming/portable endpoints.
    pub fn with_knowledge_controller(mut self, controller: Arc<dyn KnowledgeController>) -> Self {
        self.knowledge = Some(controller);
        self
    }

    /// Attaches an optional `LlmProvider` judge target for automatic evaluations.
    pub fn with_judge_provider(
        mut self,
        provider: Arc<dyn LlmProvider>,
        target: ModelTarget,
    ) -> Self {
        self.judge = Some((provider, target));
        self
    }

    /// Overrides environment pause state (primarily for tests).
    pub fn with_env_enabled(mut self, enabled: bool) -> Self {
        self.env_enabled = enabled;
        self
    }

    /// Returns the learning root directory path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns whether `CODEBERG_LEARNING_USE` allows Learning execution.
    pub fn env_enabled(&self) -> bool {
        self.env_enabled
    }

    /// Returns the optional attached `KnowledgeController`.
    pub fn knowledge_controller(&self) -> Option<&Arc<dyn KnowledgeController>> {
        self.knowledge.as_ref()
    }

    /// Returns the optional attached LLM judge provider and target.
    pub fn judge_provider(&self) -> Option<(&Arc<dyn LlmProvider>, &ModelTarget)> {
        self.judge.as_ref().map(|(p, t)| (p, t))
    }

    /// Reads current persisted settings with corrupt-safe pause fallback.
    pub fn settings(&self) -> Result<LearningSettings, LearningError> {
        read_settings(&self.root)
    }

    /// Strictly validates and persists a partial JSON settings patch, applying opt-out side effects.
    pub fn update_settings(&self, patch: &Value) -> Result<LearningSettings, LearningError> {
        let current = read_settings(&self.root)?;
        validate_settings_patch(&current, patch)?;

        let next = apply_settings_patch(&current, patch)?;
        write_settings(&self.root, &next)?;

        if !(next.enabled && next.portable) {
            PortableStore::new(&self.root).remove_pack()?;
        } else if portable_inputs_changed(&current, &next) {
            let _ = self.queue.enqueue(
                JobKind::SyncPortable,
                "portable-sync",
                EnqueueOptions {
                    requeue_completed: true,
                    source_refresh: false,
                },
            );
        }

        if !(next.enabled && next.codebase_learnings) {
            if let Some(controller) = &self.knowledge {
                controller.cancel_study();
            }
        }

        Ok(next)
    }

    /// Syncs new assistant attempts from a saved session when history capture is active.
    pub fn record_session(
        &self,
        conversation_id: &str,
        messages: &[Value],
        repositories: &[RepositoryVersion],
    ) -> Result<(), LearningError> {
        self.record_session_with_parent(conversation_id, messages, repositories, None)
    }

    /// Syncs new assistant attempts from a saved session, linking initial turns to `parent_id`.
    pub fn record_session_with_parent(
        &self,
        conversation_id: &str,
        messages: &[Value],
        repositories: &[RepositoryVersion],
        parent_id: Option<&str>,
    ) -> Result<(), LearningError> {
        if !self.env_enabled {
            return Ok(());
        }

        let settings = self.settings()?;

        if !settings.enabled || !settings.history || !settings.history_capture {
            return Ok(());
        }

        record_session_with_parent(
            &self.events,
            conversation_id,
            messages,
            repositories,
            parent_id,
        )?;
        Ok(())
    }

    /// Validates pause state, persists feedback, and enqueues follow-up extraction jobs.
    pub fn submit_feedback(&self, submission: &FeedbackSubmission) -> Result<Value, LearningError> {
        if !self.env_enabled {
            return Err(LearningError::Paused(
                "Learning is paused by CODEBERG_LEARNING_USE.".into(),
            ));
        }

        let settings = self.settings()?;

        if !settings.enabled || !settings.history || !settings.history_capture {
            return Err(LearningError::Paused(
                "Learning history is paused. Enable it in Settings.".into(),
            ));
        }

        let (feedback, interaction_id) = feedback_for_message(&self.events, submission)?;
        self.enqueue_feedback_jobs(&settings, &interaction_id, submission.reason.as_deref());

        let events = self.events.read_events()?;
        let history = interaction_history(&events, &interaction_id);
        let any_captured = history.feedback.iter().any(captures_knowledge);

        if any_captured && !captures_knowledge(&feedback) {
            let _ = KnowledgeStore::new(&self.root).invalidate_interaction(&interaction_id);
        }

        let mut payload = json!({ "feedback": feedback });

        if settings.knowledge && settings.knowledge_capture && any_captured {
            let opts = EnqueueOptions {
                requeue_completed: true,
                source_refresh: false,
            };

            if let Ok(job) = self
                .queue
                .enqueue(JobKind::ExtractKnowledge, &interaction_id, opts)
            {
                payload["jobId"] = json!(job.job_id);
                payload["jobStatus"] = json!(job.status.as_str());
            }
        }

        Ok(payload)
    }

    /// Returns effective feedback ratings for a conversation or single message.
    pub fn conversation_feedback(
        &self,
        conversation_id: &str,
        message_id: Option<&str>,
    ) -> Result<Value, LearningError> {
        conversation_feedback(&self.events, conversation_id, message_id)
    }

    /// Promotes or dismisses a dataset candidate after enforcing pause settings.
    pub fn review_candidate(
        &self,
        id: &str,
        decision: &str,
        oracle: Option<Value>,
    ) -> Result<Value, LearningError> {
        if !matches!(decision, "training" | "eval" | "dismiss") {
            return Err(LearningError::InvalidInput(
                "invalid review decision".into(),
            ));
        }

        let settings = self.settings()?;
        let paused = !self.env_enabled
            || !settings.enabled
            || !settings.datasets
            || (decision == "training" && !settings.training)
            || (decision == "eval" && !settings.evals);

        if paused {
            return Err(LearningError::Paused(
                "This review component is paused. Enable it in Settings → Learning.".into(),
            ));
        }

        let result = match decision {
            "dismiss" => self.datasets.dismiss(id)?,
            "training" => self.datasets.promote(
                id,
                DatasetBucket::Training,
                Provenance::UserConfirmed,
                oracle,
            )?,
            _ => {
                let promoted = self.datasets.promote(
                    id,
                    DatasetBucket::Eval,
                    Provenance::UserConfirmed,
                    oracle,
                )?;

                if settings.enabled && settings.datasets && settings.evals {
                    let _ = self.queue.enqueue(
                        JobKind::EvaluateOutput,
                        &promoted.id,
                        EnqueueOptions {
                            requeue_completed: true,
                            source_refresh: false,
                        },
                    );
                }

                promoted
            }
        };

        serde_json::to_value(result).map_err(|err| LearningError::Storage(err.to_string()))
    }

    fn enqueue_feedback_jobs(
        &self,
        settings: &LearningSettings,
        interaction_id: &str,
        reason: Option<&str>,
    ) {
        let opts = EnqueueOptions {
            requeue_completed: true,
            source_refresh: false,
        };

        if settings.datasets {
            let _ = self
                .queue
                .enqueue(JobKind::ExtractDataset, interaction_id, opts);
        }

        if settings.profile && reason.is_some_and(|r| !r.trim().is_empty()) {
            let _ = self
                .queue
                .enqueue(JobKind::ExtractProfile, interaction_id, opts);
        }
    }
}

fn portable_inputs_changed(current: &LearningSettings, next: &LearningSettings) -> bool {
    current.enabled != next.enabled
        || current.portable != next.portable
        || current.portable_notes != next.portable_notes
        || current.profile != next.profile
        || current.knowledge != next.knowledge
        || current.categories != next.categories
}

fn captures_knowledge(feedback: &FeedbackRecord) -> bool {
    matches!(feedback.label.as_str(), "solved" | "mostly_correct")
}
