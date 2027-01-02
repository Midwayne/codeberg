//! Evaluation execution pipeline persisting tasks, checkpoints, and final reports.

use std::sync::Arc;

use codeberg_llm::{LlmProvider, ModelTarget};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;

use super::dataset_types::{DatasetBucket, DatasetExample};
use super::eval_metrics::{deterministic_output_scorers, summarize_scores};
use super::eval_types::{
    AutomaticEvalReport, EvalRepoCommit, EvaluationCandidateOutput, EvaluationCheckpoint,
    EvaluationConfiguration, EvaluationTask, OutputReport, OutputResult, RetrievalRun, ScorerInput,
};
use super::evals::EvaluationStore;
use super::judge::judge_output_with_provider;
use super::retrieval_metrics::score_retrieval_runs;
use super::types::{now_rfc3339, stable_id, RepositoryVersion};

pub(super) async fn execute_evaluation(
    store: &EvaluationStore,
    example: &DatasetExample,
    configuration: EvaluationConfiguration,
    repositories: Vec<RepositoryVersion>,
    candidate: EvaluationCandidateOutput,
    judge_provider: Option<(&Arc<dyn LlmProvider>, &ModelTarget)>,
    cancel: CancellationToken,
) -> Result<AutomaticEvalReport, LearningError> {
    if example.state != DatasetBucket::Eval.as_str() {
        return Err(LearningError::InvalidInput(
            "Output scoring requires reviewed held-out examples".into(),
        ));
    }

    let oracle = example
        .review
        .as_ref()
        .and_then(|r| r.oracle.as_ref())
        .ok_or_else(|| {
            LearningError::InvalidInput("eval requires reviewed oracle and provenance".into())
        })?;

    let eval_id = stable_id(
        "evaluation",
        &[
            "read-only-rag-v1",
            &serde_json::to_string(example).unwrap_or_default(),
            &serde_json::to_string(&configuration).unwrap_or_default(),
            &serde_json::to_string(&repositories).unwrap_or_default(),
        ],
    );

    let task = EvaluationTask {
        id: eval_id.clone(),
        harness_version: 1,
        example_id: example.id.clone(),
        source_revision: example.source_revision.clone(),
        configuration: configuration.clone(),
        repositories: repositories.clone(),
    };
    store.save_task(&task)?;

    let scorer_input = ScorerInput {
        input: example.query.clone(),
        output: candidate.output.clone(),
        expected: oracle.get("expected").cloned(),
        context: candidate.context.clone(),
        output_format: oracle
            .get("output_format")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };

    let mut scores = deterministic_output_scorers(&scorer_input);
    let mut scorer_names = vec!["exact_match", "valid_json"];

    if let (Some(judge_cfg), Some((provider, target))) = (&configuration.judge, judge_provider) {
        let judged =
            judge_output_with_provider(provider, target, &judge_cfg.model, &scorer_input, cancel)
                .await;

        scores.extend(judged);
        scorer_names.extend(["factuality", "faithfulness"]);
    }

    let checkpoint = EvaluationCheckpoint {
        candidate: Some(candidate.clone()),
        scores: scores.clone(),
    };
    store.save_checkpoint(&eval_id, &checkpoint)?;

    let errors: Vec<String> = scores.iter().filter_map(|s| s.error.clone()).collect();
    let result = OutputResult {
        eval_id: example.id.clone(),
        source_interaction_id: example.source_interaction_id.clone(),
        source_revision: example.source_revision.clone(),
        repository_commits: example
            .repositories
            .iter()
            .map(|r| EvalRepoCommit {
                name: r.name.clone(),
                commit: r.commit.clone(),
            })
            .collect(),
        model: Some(configuration.candidate.model.clone()),
        scores,
    };

    let summary = summarize_scores(std::slice::from_ref(&result), &scorer_names);
    let output_report = OutputReport {
        version: 1,
        total: 1,
        evaluated: 1,
        missing: Vec::new(),
        results: vec![result],
        summary,
    };

    let retrieval_run = RetrievalRun {
        eval_id: example.id.clone(),
        hits: candidate.hits,
        tool_calls: candidate.tool_calls,
        retrieved_tokens: candidate.retrieved_tokens,
        latency_ms: candidate.latency_ms,
        success: candidate.success,
    };
    let retrieval = score_retrieval_runs(std::slice::from_ref(example), &[retrieval_run]);

    let status = if errors.is_empty() {
        "completed"
    } else {
        "failed"
    };
    let reason = (!errors.is_empty()).then(|| errors.join("; "));
    let self_graded = configuration
        .judge
        .as_ref()
        .is_some_and(|j| j.model == configuration.candidate.model)
        .then_some(true);

    let report = AutomaticEvalReport {
        id: eval_id,
        harness_version: 1,
        example_id: example.id.clone(),
        source_revision: example.source_revision.clone(),
        configuration,
        repositories,
        updated_at: now_rfc3339(),
        status: status.to_owned(),
        reason,
        report: Some(output_report),
        retrieval: Some(retrieval),
        self_graded,
    };

    store.save_report(&report)?;
    Ok(report)
}
