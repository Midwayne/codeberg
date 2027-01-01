//! Knowledge extraction job handler (`JobKind::ExtractKnowledge`) for `LearningWorker`.

use std::path::PathBuf;

use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::controller::KnowledgeEngine;
use crate::knowledge::extract::KnowledgeExtractor;
use crate::knowledge::extract_prompt::ExtractionInput;
use crate::knowledge::freshness::{capture_repositories, observe_sources};
use crate::knowledge::types::SourceRef;
use crate::settings::LearningSettings;

use super::events::{effective_feedback, interaction_history};
use super::queue_types::LearningJob;
use super::service::LearningRuntime;
use super::worker::WorkerModel;

/// Runs grounded Knowledge extraction for one interaction via `KnowledgeExtractor`.
pub(super) async fn run_extract_knowledge(
    runtime: &LearningRuntime,
    knowledge: &KnowledgeEngine,
    project_roots: &[PathBuf],
    model: &WorkerModel,
    job: &LearningJob,
    settings: &LearningSettings,
    cancel: CancellationToken,
) -> Result<(), LearningError> {
    let events = runtime.events.read_events()?;
    let history = interaction_history(&events, &job.interaction_id);

    if history.attempts.is_empty() {
        return Ok(());
    }

    let grades = effective_feedback(&events);
    let latest_attempt = history
        .attempts
        .iter()
        .rev()
        .find(|att| {
            grades
                .get(&att.attempt_id)
                .is_some_and(|fb| matches!(fb.label.as_str(), "solved" | "mostly_correct"))
        })
        .or_else(|| history.attempts.last());

    let Some(attempt) = latest_attempt else {
        return Ok(());
    };

    let repos = capture_repositories(project_roots).await;
    let default_repo = repos
        .first()
        .map(|repo| repo.path.clone())
        .unwrap_or_default();

    let mut source_refs: Vec<SourceRef> = Vec::new();

    for hit in &attempt.evidence_used {
        let Some(hit_path) = hit.path.as_deref() else {
            continue;
        };

        let hit_repo = hit.repo.clone().unwrap_or_else(|| default_repo.clone());

        if !source_refs
            .iter()
            .any(|item| item.repo == hit_repo && item.path == hit_path && item.symbol == hit.symbol)
        {
            source_refs.push(SourceRef {
                repo: hit_repo,
                path: hit_path.to_owned(),
                symbol: hit.symbol.clone(),
            });
        }
    }

    for path in &attempt.files_inspected {
        if !source_refs.iter().any(|item| item.path == *path) {
            source_refs.push(SourceRef {
                repo: default_repo.clone(),
                path: path.clone(),
                symbol: None,
            });
        }
    }

    let observations = observe_sources(&source_refs, &repos).await;
    let effective = grades.get(&attempt.attempt_id);
    let feedback_label = effective.map(|fb| fb.label.clone());
    let feedback_reason = effective.and_then(|fb| fb.reason.clone());

    let revisions = knowledge.store().interaction_revisions()?;
    let source_revision = revisions
        .get(&job.interaction_id)
        .cloned()
        .unwrap_or_default();
    let existing_artifacts = knowledge.store().list()?;

    let input = ExtractionInput {
        refresh: job.source_refresh,
        interaction_id: job.interaction_id.clone(),
        source_revision,
        attempt_id: attempt.attempt_id.clone(),
        user_query: attempt.user_query.clone(),
        answer: attempt.answer.clone(),
        feedback_label,
        feedback_reason,
        repositories: repos,
        existing_artifacts,
        observations,
    };

    let extractor = KnowledgeExtractor::new(model.provider.clone(), model.target.clone());
    extractor
        .extract(&input, knowledge.store(), settings, cancel)
        .await?;

    Ok(())
}
