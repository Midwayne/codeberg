//! Evaluation report storage and dashboard queries matching `local_views::learning::evaluations`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use codeberg_llm::{LlmProvider, ModelTarget};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::io::{read_json_optional, resolve_contained_path, write_json_atomic};

use super::dataset_types::DatasetExample;
use super::eval_runner::execute_evaluation;
use super::eval_types::{
    AutomaticEvalReport, EvaluationCandidateOutput, EvaluationCheckpoint, EvaluationConfiguration,
    EvaluationTask,
};
use super::queue::DurableJobQueue;
use super::queue_types::{JobKind, JobStatus};
use super::redact::redact_str;
use super::types::{is_valid_hex_id, RepositoryVersion};

/// Filesystem store for evaluation tasks, checkpoints, and reports under `<learning_root>/evaluations/`.
#[derive(Clone)]
pub struct EvaluationStore {
    root: PathBuf,
}

impl EvaluationStore {
    /// Creates an evaluation store rooted at `learning_root`.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Returns the learning root directory path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Executes deterministic scorers, optional LLM judge, and retrieval metrics, saving the report.
    pub async fn run_example(
        &self,
        example: &DatasetExample,
        configuration: EvaluationConfiguration,
        repositories: Vec<RepositoryVersion>,
        candidate: EvaluationCandidateOutput,
        judge_provider: Option<(&Arc<dyn LlmProvider>, &ModelTarget)>,
        cancel: CancellationToken,
    ) -> Result<AutomaticEvalReport, LearningError> {
        execute_evaluation(
            self,
            example,
            configuration,
            repositories,
            candidate,
            judge_provider,
            cancel,
        )
        .await
    }

    /// Saves an immutable evaluation task file under `evaluations/tasks/<id>.json`.
    pub fn save_task(&self, task: &EvaluationTask) -> Result<(), LearningError> {
        let rel = Self::rel_path("tasks", &task.id)?;
        write_json_atomic(&self.root, &rel, task)
    }

    /// Reads one immutable evaluation task after validating `evaluation-<24 hex>`.
    pub fn read_task(&self, id: &str) -> Result<Option<EvaluationTask>, LearningError> {
        let rel = Self::rel_path("tasks", id)?;
        read_json_optional(&self.root, &rel)
    }

    /// Saves a run checkpoint under `evaluations/runs/<id>.json`.
    pub fn save_checkpoint(
        &self,
        id: &str,
        checkpoint: &EvaluationCheckpoint,
    ) -> Result<(), LearningError> {
        let rel = Self::rel_path("runs", id)?;
        write_json_atomic(&self.root, &rel, checkpoint)
    }

    /// Saves a report under `evaluations/reports/<id>.json`.
    pub fn save_report(&self, report: &AutomaticEvalReport) -> Result<(), LearningError> {
        let rel = Self::rel_path("reports", &report.id)?;
        write_json_atomic(&self.root, &rel, report)
    }

    /// Reads one evaluation report after validating `evaluation-<24 hex>`.
    pub fn read_report(&self, id: &str) -> Result<Option<AutomaticEvalReport>, LearningError> {
        let rel = Self::rel_path("reports", id)?;
        let report = read_json_optional::<AutomaticEvalReport>(&self.root, &rel)?;

        Ok(report.map(with_self_grading))
    }

    /// Lists up to 50 reports sorted newest-first matching `local_views::learning::evaluations`.
    pub fn list_reports(&self) -> Result<Vec<AutomaticEvalReport>, LearningError> {
        let dir = resolve_contained_path(&self.root, Path::new("evaluations/reports"))?;

        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(LearningError::Storage(err.to_string())),
        };

        let mut reports = Vec::new();

        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };

            if !is_valid_hex_id(id, "evaluation-") {
                continue;
            }

            if let Ok(Some(report)) = self.read_report(id) {
                reports.push(report);
            }
        }

        reports.sort_by(|left, right| {
            right
                .updated_at
                .cmp(&left.updated_at)
                .then_with(|| right.id.cmp(&left.id))
        });
        reports.truncate(50);

        Ok(reports)
    }

    /// Returns `{ reports, jobs }` matching `GET /api/learning/evaluations`.
    pub fn dashboard(&self, queue: &DurableJobQueue) -> Result<Value, LearningError> {
        let reports = self.list_reports()?;
        let mut jobs = Vec::new();

        for status in [JobStatus::Pending, JobStatus::Processing, JobStatus::Failed] {
            for mut job in queue.list(status)? {
                if job.kind != JobKind::EvaluateOutput {
                    continue;
                }

                job.last_error = job.last_error.map(|err| redact_str(&err));
                jobs.push(job);
            }
        }

        Ok(json!({
            "reports": reports,
            "jobs": jobs,
        }))
    }

    fn rel_path(bucket: &str, id: &str) -> Result<PathBuf, LearningError> {
        if !is_valid_hex_id(id, "evaluation-") {
            return Err(LearningError::InvalidInput("invalid evaluation id".into()));
        }

        Ok(Path::new("evaluations")
            .join(bucket)
            .join(format!("{id}.json")))
    }
}

fn with_self_grading(mut report: AutomaticEvalReport) -> AutomaticEvalReport {
    if report
        .configuration
        .judge
        .as_ref()
        .is_some_and(|judge| judge.model == report.configuration.candidate.model)
    {
        report.self_graded = Some(true);
    }

    report
}
