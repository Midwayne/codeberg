//! Dreaming consolidation job enqueueing, decision validation, freshness checks, and dashboard views.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::LearningError;
use crate::knowledge::dreaming::DreamingStore;
use crate::knowledge::dreaming_io::list_dreaming_jobs;
use crate::knowledge::dreaming_projection::{
    project_dreaming, summarize_report, DreamingDecision, DreamingReport, DreamingStatus,
};
use crate::knowledge::freshness::fresh_knowledge_artifacts;
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::types::{artifact_fingerprint, KnowledgeArtifact, RepositoryVersion};
use crate::learning::queue::{DurableJobQueue, EnqueueOptions};
use crate::learning::queue_types::{JobKind, JobStatus};
use crate::settings::LearningSettings;

/// Returns true when a dreaming interaction ID represents a scheduled daily run.
pub fn is_daily_dreaming(interaction_id: &str) -> bool {
    interaction_id.starts_with("dream-daily-")
}

/// Validates report status transition and category settings, returning the target status.
pub(crate) fn next_decision_status(
    report: &DreamingReport,
    action: DreamingDecision,
    settings: &LearningSettings,
) -> Result<DreamingStatus, LearningError> {
    let valid_transition = match action {
        DreamingDecision::Undo => report.status == DreamingStatus::Applied,
        DreamingDecision::Apply | DreamingDecision::Dismiss => {
            report.status == DreamingStatus::Proposed
        }
    };

    if !valid_transition {
        return Err(LearningError::Conflict(
            "dreaming report already decided".into(),
        ));
    }

    if action == DreamingDecision::Apply
        && report
            .changes
            .iter()
            .any(|change| !change.before.category.is_enabled(&settings.categories))
    {
        return Err(LearningError::Conflict(
            "A report category is paused.".into(),
        ));
    }

    Ok(match action {
        DreamingDecision::Apply => DreamingStatus::Applied,
        DreamingDecision::Undo => DreamingStatus::Undone,
        DreamingDecision::Dismiss => DreamingStatus::Dismissed,
    })
}

/// Computes which applied reports remain `in_effect` against current fresh base artifacts.
pub(crate) async fn compute_in_effect(
    dreaming: &DreamingStore,
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
) -> Result<BTreeSet<String>, LearningError> {
    let reports = dreaming.list()?;

    if !reports.iter().any(|r| r.status == DreamingStatus::Applied) {
        return Ok(BTreeSet::new());
    }

    let artifacts = store.list()?;
    let fresh = fresh_knowledge_artifacts(store, &artifacts, repos).await?;
    let fresh_ids: BTreeSet<String> = fresh.into_iter().map(|a| a.id).collect();
    let (_, in_effect) = project_dreaming(&artifacts, &reports, &fresh_ids);

    Ok(in_effect)
}

/// Ensures every `before` artifact in `report` is fresh and unchanged before applying.
pub(crate) async fn ensure_report_current(
    dreaming: &DreamingStore,
    report: &DreamingReport,
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
) -> Result<(), LearningError> {
    if report.changes.is_empty() {
        return Err(LearningError::Conflict(
            "dreaming report has no changes".into(),
        ));
    }

    let artifacts = store.list()?;
    let fresh = fresh_knowledge_artifacts(store, &artifacts, repos).await?;
    let fresh_ids: BTreeSet<String> = fresh.into_iter().map(|a| a.id).collect();
    let all_reports = dreaming.list()?;
    let (projected, _) = project_dreaming(&artifacts, &all_reports, &fresh_ids);
    let current: HashMap<String, KnowledgeArtifact> = projected
        .into_iter()
        .filter(|a| fresh_ids.contains(&a.id))
        .map(|a| (a.id.clone(), a))
        .collect();

    let all_current = report.changes.iter().all(|change| {
        current
            .get(&change.before.id)
            .is_some_and(|item| artifact_fingerprint(item) == artifact_fingerprint(&change.before))
    });

    if all_current {
        Ok(())
    } else {
        Err(LearningError::Conflict(
            "stale dreaming report; generate a new report against current knowledge".into(),
        ))
    }
}

/// Queues a canonical `consolidate_knowledge` job via `DurableJobQueue`, deduplicating active manual runs.
pub(crate) fn enqueue_dreaming_job(
    root: &Path,
    settings: &LearningSettings,
) -> Result<Value, LearningError> {
    if !settings.enabled || !settings.knowledge {
        return Err(LearningError::Conflict(
            "Daily reports are paused or have no learning model.".into(),
        ));
    }

    let queue = DurableJobQueue::new(root.to_path_buf());

    for status in [JobStatus::Pending, JobStatus::Processing] {
        for existing in queue.list(status)? {
            if existing.kind == JobKind::ConsolidateKnowledge
                && !is_daily_dreaming(&existing.interaction_id)
            {
                return serde_json::to_value(existing)
                    .map_err(|err| LearningError::Storage(err.to_string()));
            }
        }
    }

    let interaction_id = format!("dream-{}", Uuid::new_v4());
    let job = queue.enqueue(
        JobKind::ConsolidateKnowledge,
        &interaction_id,
        EnqueueOptions::default(),
    )?;

    serde_json::to_value(job).map_err(|err| LearningError::Storage(err.to_string()))
}

/// Builds the dreaming dashboard JSON matching `backend/src/local_views/learning/dreaming.rs`.
pub(crate) async fn build_dashboard(
    root: &Path,
    dreaming: &DreamingStore,
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
    settings: &LearningSettings,
) -> Result<Value, LearningError> {
    let reports = dreaming.list()?;
    let latest = reports
        .first()
        .map(|report| report.created_at.as_str())
        .unwrap_or("");
    let jobs = list_dreaming_jobs(root, latest);
    let in_effect = compute_in_effect(dreaming, store, repos)
        .await
        .unwrap_or_default();
    let summaries: Vec<Value> = reports
        .iter()
        .take(20)
        .map(|report| summarize_report(report, &in_effect))
        .collect();

    Ok(json!({
        "reports": summaries,
        "jobs": jobs,
        "canGenerate": settings.enabled && settings.knowledge,
    }))
}
