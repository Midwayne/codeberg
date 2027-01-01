//! Exhaustive job dispatcher for all 7 `JobKind` variants executed by `LearningWorker`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::Utc;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::controller::KnowledgeEngine;
use crate::settings::{DatasetKindsSettings, LearningSettings};

use super::queue::EnqueueOptions;
use super::queue_policy::classify_failure;
use super::queue_types::{JobKind, LearningJob};
use super::service::LearningRuntime;
use super::worker::{WorkerModel, WorkerModelResolver};
use super::worker_dreaming::run_consolidate_knowledge;
use super::worker_eval::run_evaluate_output;
use super::worker_knowledge::run_extract_knowledge;
use super::worker_portable::{
    run_rewrite_portable, run_sync_portable, PORTABLE_BACKFILL_INTERACTION,
    PORTABLE_SYNC_INTERACTION,
};
use super::worker_profile::run_extract_profile;

/// Returns true when executing `kind` requires a configured learning LLM model.
pub(super) fn requires_learning_model(kind: JobKind) -> bool {
    match kind {
        JobKind::ExtractKnowledge
        | JobKind::ExtractProfile
        | JobKind::ConsolidateKnowledge
        | JobKind::RewritePortable => true,
        JobKind::ExtractDataset | JobKind::SyncPortable | JobKind::EvaluateOutput => false,
    }
}

/// Runs one claimed job and completes, releases, or fails it durably in `runtime.queue`.
pub(super) async fn execute_claimed_job(
    runtime: &LearningRuntime,
    knowledge: &KnowledgeEngine,
    models: &dyn WorkerModelResolver,
    project_roots: &[PathBuf],
    job: &LearningJob,
    settings: &LearningSettings,
    cancel: CancellationToken,
) -> Result<(), LearningError> {
    let outcome = dispatch_job(
        runtime,
        knowledge,
        models,
        project_roots,
        job,
        settings,
        cancel,
    )
    .await;
    let now = Utc::now();

    match outcome {
        Ok(has_more) => {
            runtime.queue.complete(job, now)?;
            follow_portable(runtime, job, settings, has_more);
        }
        Err(LearningError::Cancelled) | Err(LearningError::Paused(_)) => {
            runtime.queue.release(job, now)?;
        }
        Err(err) => {
            let message = err.to_string();
            let category = classify_failure(&message, None);
            runtime.queue.fail(job, category, &message, None, now)?;
        }
    }

    Ok(())
}

async fn dispatch_job(
    runtime: &LearningRuntime,
    knowledge: &KnowledgeEngine,
    models: &dyn WorkerModelResolver,
    project_roots: &[PathBuf],
    job: &LearningJob,
    settings: &LearningSettings,
    cancel: CancellationToken,
) -> Result<bool, LearningError> {
    match job.kind {
        JobKind::ExtractDataset => {
            let kinds = dataset_kinds_map(&settings.kinds);
            runtime
                .datasets
                .extract(&job.interaction_id, Some(&kinds))?;
            Ok(false)
        }
        JobKind::ExtractKnowledge => {
            let model = require_model(models).await?;
            run_extract_knowledge(
                runtime,
                knowledge,
                project_roots,
                &model,
                job,
                settings,
                cancel,
            )
            .await?;
            Ok(false)
        }
        JobKind::ExtractProfile => {
            let model = require_model(models).await?;
            run_extract_profile(runtime, &model, job, cancel).await?;
            Ok(false)
        }
        JobKind::ConsolidateKnowledge => {
            let model = require_model(models).await?;
            run_consolidate_knowledge(knowledge, project_roots, &model, job, settings, cancel)
                .await?;
            Ok(false)
        }
        JobKind::SyncPortable => {
            run_sync_portable(knowledge, &runtime.queue, project_roots, settings).await?;
            Ok(false)
        }
        JobKind::RewritePortable => {
            let model = require_model(models).await?;
            run_rewrite_portable(knowledge, project_roots, &model, settings, cancel).await
        }
        JobKind::EvaluateOutput => {
            let learning_model = models.learning_model().await;
            let judge_model = models.judge_model().await;
            run_evaluate_output(
                runtime,
                project_roots,
                learning_model.as_ref(),
                judge_model.as_ref(),
                job,
                cancel,
            )
            .await?;
            Ok(false)
        }
    }
}

async fn require_model(models: &dyn WorkerModelResolver) -> Result<WorkerModel, LearningError> {
    models
        .learning_model()
        .await
        .ok_or_else(|| LearningError::Paused("Learning model is not configured.".into()))
}

fn follow_portable(
    runtime: &LearningRuntime,
    job: &LearningJob,
    settings: &LearningSettings,
    has_more: bool,
) {
    if !settings.enabled || !settings.portable {
        return;
    }

    let opts = EnqueueOptions {
        requeue_completed: true,
        source_refresh: false,
    };

    match job.kind {
        JobKind::ExtractKnowledge | JobKind::ConsolidateKnowledge | JobKind::ExtractProfile => {
            let _ = runtime
                .queue
                .enqueue(JobKind::SyncPortable, PORTABLE_SYNC_INTERACTION, opts);
        }
        JobKind::RewritePortable if has_more => {
            let _ = runtime.queue.enqueue(
                JobKind::RewritePortable,
                PORTABLE_BACKFILL_INTERACTION,
                opts,
            );
        }
        JobKind::ExtractDataset
        | JobKind::SyncPortable
        | JobKind::RewritePortable
        | JobKind::EvaluateOutput => {}
    }
}

fn dataset_kinds_map(kinds: &DatasetKindsSettings) -> BTreeMap<String, bool> {
    BTreeMap::from([
        ("retrieval".to_owned(), kinds.retrieval),
        ("sft".to_owned(), kinds.sft),
        ("preferences".to_owned(), kinds.preferences),
        ("rlvr".to_owned(), kinds.rlvr),
        ("hard_negatives".to_owned(), kinds.hard_negatives),
        (
            "hard_negative_candidates".to_owned(),
            kinds.hard_negative_candidates,
        ),
    ])
}
