//! Portable memory pack sync and LLM backfill rewrite handlers for `LearningWorker`.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Utc;
use codeberg_llm::{Message, ModelRequest, SystemBlock};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::controller::{load_profile_notes, KnowledgeEngine};
use crate::knowledge::extract_json::parse_model_json;
use crate::knowledge::freshness::{capture_repositories, current_verified_artifacts};
use crate::knowledge::portable_pack::{
    portable_fingerprint, procedure_entry, select_sources, source_info,
};
use crate::knowledge::portable_types::{PortableEntry, PortableKind};
use crate::knowledge::redact::redact_text;
use crate::knowledge::types::{KnowledgeArtifact, KnowledgeCategory};
use crate::settings::LearningSettings;

use super::queue::{DurableJobQueue, EnqueueOptions};
use super::queue_types::{JobKind, JobStatus};
use super::worker::WorkerModel;
use super::worker_dreaming::collect_text;

pub(super) const PORTABLE_SYNC_INTERACTION: &str = "portable-sync";
pub(super) const PORTABLE_BACKFILL_INTERACTION: &str = "portable-backfill";
const BACKFILL_BATCH_SIZE: usize = 5;

const REWRITE_SYSTEM: &str = "Rewrite a verified codebase Knowledge finding into a concise portable memory entry. \
Return ONLY JSON: {\"kind\": \"concept\"|\"data\"|\"api\"|\"procedure\"|\"rule\", \"title\": string, \"summary\": string, \"facts\": [string], \"caveats\": [string]}.";

/// Pure local portable pack sync: converts procedures, publishes pack, and enqueues backfill if needed.
pub(super) async fn run_sync_portable(
    knowledge: &KnowledgeEngine,
    queue: &DurableJobQueue,
    project_roots: &[PathBuf],
    settings: &LearningSettings,
) -> Result<(), LearningError> {
    if !settings.enabled || !settings.portable {
        knowledge.portable().remove_pack()?;
        return Ok(());
    }

    let all = knowledge.store().list()?;
    let repos = capture_repositories(project_roots).await;
    let fresh = current_verified_artifacts(knowledge.store(), &all, &repos).await?;
    let sources = select_sources(&fresh, settings);

    for artifact in &sources {
        if artifact.category == KnowledgeCategory::Procedures {
            knowledge.portable().put_entry(&procedure_entry(artifact))?;
        }
    }

    let notes = load_profile_notes(knowledge.root(), settings);
    let pack = knowledge.portable().assemble(&sources, &notes, settings)?;
    knowledge.portable().publish(&pack, settings)?;

    if pack.pending > 0 && settings.knowledge && !backfill_failed(queue)? {
        let _ = queue.enqueue(
            JobKind::RewritePortable,
            PORTABLE_BACKFILL_INTERACTION,
            EnqueueOptions {
                requeue_completed: true,
                source_refresh: false,
            },
        );
    }

    Ok(())
}

/// Rewrites up to one batch of pending findings into cached `PortableEntry` JSON files.
///
/// Returns `true` when additional pending findings remain for another batch.
pub(super) async fn run_rewrite_portable(
    knowledge: &KnowledgeEngine,
    project_roots: &[PathBuf],
    model: &WorkerModel,
    settings: &LearningSettings,
    cancel: CancellationToken,
) -> Result<bool, LearningError> {
    if !settings.enabled || !settings.portable || !settings.knowledge {
        return Ok(false);
    }

    let all = knowledge.store().list()?;
    let repos = capture_repositories(project_roots).await;
    let fresh = current_verified_artifacts(knowledge.store(), &all, &repos).await?;
    let sources = select_sources(&fresh, settings);
    let existing = knowledge.portable().list_entries()?;
    let skipped = knowledge.portable().skipped()?;
    let by_id: HashMap<&str, &PortableEntry> = existing
        .iter()
        .map(|entry| (entry.source.artifact_id.as_str(), entry))
        .collect();

    let pending: Vec<&KnowledgeArtifact> = sources
        .iter()
        .filter(|artifact| {
            if artifact.category == KnowledgeCategory::Procedures {
                return false;
            }

            let fp = portable_fingerprint(artifact);
            let up_to_date = by_id
                .get(artifact.id.as_str())
                .is_some_and(|entry| entry.source.fingerprint == fp);
            let is_skipped = skipped.get(&artifact.id).is_some_and(|val| val == &fp);

            !up_to_date && !is_skipped
        })
        .collect();

    let batch_len = pending.len().min(BACKFILL_BATCH_SIZE);

    for artifact in pending.iter().take(batch_len) {
        let entry = rewrite_single_artifact(artifact, model, cancel.clone()).await?;
        knowledge.portable().put_entry(&entry)?;
    }

    let notes = load_profile_notes(knowledge.root(), settings);
    let pack = knowledge.portable().assemble(&sources, &notes, settings)?;
    knowledge.portable().publish(&pack, settings)?;

    Ok(pending.len() > batch_len)
}

async fn rewrite_single_artifact(
    artifact: &KnowledgeArtifact,
    model: &WorkerModel,
    cancel: CancellationToken,
) -> Result<PortableEntry, LearningError> {
    let prompt = serde_json::to_string_pretty(&json!({
        "id": artifact.id,
        "category": artifact.category.as_str(),
        "title": artifact.title,
        "body": artifact.body,
    }))
    .unwrap_or_else(|_| "{}".to_owned());

    let request = ModelRequest {
        target: model.target.clone(),
        system: vec![SystemBlock::new(REWRITE_SYSTEM)],
        messages: vec![Message::user_text(prompt)],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(1_024),
        temperature: Some(0.0),
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let response = model.provider.generate(request, cancel).await?;
    let parsed = parse_model_json(&collect_text(&response.content), "portable_rewrite")?;

    let kind = match parsed.get("kind").and_then(Value::as_str).unwrap_or("") {
        "data" => PortableKind::Data,
        "api" => PortableKind::Api,
        "procedure" => PortableKind::Procedure,
        "rule" => PortableKind::Rule,
        _ => PortableKind::Concept,
    };

    let title = parsed
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&artifact.title);
    let summary = parsed
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(title);

    Ok(PortableEntry {
        schema_version: 1,
        kind,
        title: redact_text(title),
        summary: redact_text(summary),
        facts: string_vec(&parsed, "facts"),
        fields: Vec::new(),
        steps: string_vec(&parsed, "steps"),
        examples: Vec::new(),
        caveats: string_vec(&parsed, "caveats"),
        source: source_info(artifact),
        written_at: Utc::now().to_rfc3339(),
    })
}

fn string_vec(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(redact_text)
        .collect()
}

fn backfill_failed(queue: &DurableJobQueue) -> Result<bool, LearningError> {
    Ok(queue
        .list(JobStatus::Failed)?
        .into_iter()
        .any(|job| job.kind == JobKind::RewritePortable))
}
