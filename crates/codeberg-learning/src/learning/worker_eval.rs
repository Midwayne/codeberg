//! Automatic evaluation job handler (`JobKind::EvaluateOutput`) for `LearningWorker`.

use std::path::PathBuf;

use codeberg_llm::{Message, ModelRequest};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::freshness::capture_repositories;

use super::dataset_types::DatasetBucket;
use super::eval_types::{EvaluationCandidateOutput, EvaluationConfiguration, EvaluationModel};
use super::queue_types::LearningJob;
use super::service::LearningRuntime;
use super::types::RepositoryVersion;
use super::worker::WorkerModel;
use super::worker_dreaming::collect_text;

/// Runs automatic evaluation for one promoted `DatasetBucket::Eval` example.
pub(super) async fn run_evaluate_output(
    runtime: &LearningRuntime,
    project_roots: &[PathBuf],
    learning_model: Option<&WorkerModel>,
    judge_model: Option<&WorkerModel>,
    job: &LearningJob,
    cancel: CancellationToken,
) -> Result<(), LearningError> {
    let active = runtime.datasets.active(DatasetBucket::Eval)?;
    let (example, task_override) = if job.interaction_id.starts_with("evaluation-") {
        let Some(task) = runtime.evals.read_task(&job.interaction_id)? else {
            return Ok(());
        };

        let Some(example) = active
            .into_iter()
            .find(|row| row.id == task.example_id && row.source_revision == task.source_revision)
        else {
            return Ok(());
        };

        (example, Some(task))
    } else {
        let Some(example) = active.into_iter().find(|row| {
            row.id == job.interaction_id || row.source_interaction_id == job.interaction_id
        }) else {
            return Ok(());
        };

        (example, None)
    };

    let (candidate_name, output_value) = if let Some(model) = learning_model {
        let request = ModelRequest {
            target: model.target.clone(),
            system: Vec::new(),
            messages: vec![Message::user_text(example.query.clone())],
            tools: Vec::new(),
            reasoning_effort: None,
            max_tokens: Some(2_048),
            temperature: Some(0.0),
            response_format: None,
            cache_control: None,
            prompt_cache_key: None,
        };
        let response = model.provider.generate(request, cancel.clone()).await?;
        let text = collect_text(&response.content);
        let name = format!("{}:{}", model.target.provider, model.target.model);
        (name, Value::String(text))
    } else {
        let saved_answer = example
            .payload
            .get("answer")
            .cloned()
            .unwrap_or(Value::Null);
        ("recorded".to_owned(), saved_answer)
    };

    let judge_pair = judge_model
        .map(|m| (&m.provider, &m.target))
        .or_else(|| runtime.judge_provider());

    let (config, repos) = if let Some(task) = task_override {
        (task.configuration, task.repositories)
    } else {
        let judge_cfg = judge_pair.map(|(_, target)| {
            let name = format!("{}:{}", target.provider, target.model);
            EvaluationModel {
                key: name.clone(),
                model: name,
                effort: "default".to_owned(),
                context_window: 128_000,
            }
        });

        let config = EvaluationConfiguration {
            candidate: EvaluationModel {
                key: candidate_name.clone(),
                model: candidate_name,
                effort: "default".to_owned(),
                context_window: 128_000,
            },
            judge: judge_cfg,
        };

        let repos: Vec<RepositoryVersion> = capture_repositories(project_roots)
            .await
            .into_iter()
            .map(|repo| RepositoryVersion {
                path: repo.path,
                branch: repo.branch,
                commit: repo.commit,
            })
            .collect();

        (config, repos)
    };

    let candidate = EvaluationCandidateOutput {
        output: output_value,
        context: None,
        hits: Vec::new(),
        tool_calls: None,
        retrieved_tokens: None,
        latency_ms: None,
        success: Some(true),
    };

    runtime
        .evals
        .run_example(&example, config, repos, candidate, judge_pair, cancel)
        .await?;

    Ok(())
}
