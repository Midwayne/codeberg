//! Dreaming consolidation job execution (`JobKind::ConsolidateKnowledge`).

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Utc;
use codeberg_llm::{ContentBlock, Message, ModelRequest, SystemBlock};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::LearningError;
use crate::knowledge::controller::KnowledgeEngine;
use crate::knowledge::dreaming::DreamingStore;
use crate::knowledge::dreaming_types::{
    DreamingChange, DreamingInputRef, DreamingReport, DreamingStatus,
};
use crate::knowledge::extract_json::parse_model_json;
use crate::knowledge::freshness::{
    capture_repositories, fresh_knowledge_artifacts, projected_knowledge_artifacts,
};
use crate::knowledge::redact::redact_text;
use crate::knowledge::types::{
    artifact_fingerprint, with_user_notes, without_user_notes, KnowledgeArtifact, KnowledgeStatus,
};
use crate::settings::LearningSettings;

use super::queue_types::LearningJob;
use super::worker::WorkerModel;

const DREAMING_SYSTEM: &str = "You consolidate verified codebase Knowledge artifacts. \
Return ONLY JSON: {\"summary\": string, \"changes\": [{\"id\": string, \"title\": string, \"body\": string, \"status\": \"active\"|\"archived\", \"reason\": string}]}. \
Propose changes only for listed artifact IDs when merging duplicates, tightening wording, or archiving superseded entries.";

/// Executes one `consolidate_knowledge` job and persists a proposed `DreamingReport` when changes exist.
pub(super) async fn run_consolidate_knowledge(
    knowledge: &KnowledgeEngine,
    project_roots: &[PathBuf],
    model: &WorkerModel,
    job: &LearningJob,
    settings: &LearningSettings,
    cancel: CancellationToken,
) -> Result<(), LearningError> {
    let repos = capture_repositories(project_roots).await;
    let projected = projected_knowledge_artifacts(knowledge.store(), &repos).await?;
    let verified = fresh_knowledge_artifacts(knowledge.store(), &projected, &repos).await?;
    let eligible: Vec<KnowledgeArtifact> = verified
        .into_iter()
        .filter(|artifact| artifact.category.is_enabled(&settings.categories))
        .collect();

    if eligible.is_empty() {
        return Ok(());
    }

    let prompt = build_dreaming_prompt(&eligible);
    let request = ModelRequest {
        target: model.target.clone(),
        system: vec![SystemBlock::new(DREAMING_SYSTEM)],
        messages: vec![Message::user_text(prompt)],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(4_096),
        temperature: Some(0.0),
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let response = model.provider.generate(request, cancel).await?;
    let raw_text = collect_text(&response.content);
    let parsed = parse_model_json(&raw_text, "dreaming")?;
    let by_id: HashMap<&str, &KnowledgeArtifact> = eligible
        .iter()
        .map(|artifact| (artifact.id.as_str(), artifact))
        .collect();

    let changes = parse_dreaming_changes(&parsed, &by_id);

    if changes.is_empty() {
        return Ok(());
    }

    let summary = parsed
        .get("summary")
        .and_then(Value::as_str)
        .map(|text| redact_text(text.trim()))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "Proposed knowledge consolidation.".to_owned());

    let report_id = if DreamingStore::validate_id(&job.interaction_id).is_ok()
        && knowledge.dreaming().get(&job.interaction_id)?.is_none()
    {
        job.interaction_id.clone()
    } else {
        format!("dream-{}", Uuid::new_v4().simple())
    };

    let inputs: Vec<DreamingInputRef> = eligible
        .iter()
        .map(|artifact| DreamingInputRef {
            id: artifact.id.clone(),
            fingerprint: artifact_fingerprint(artifact),
        })
        .collect();

    let report = DreamingReport {
        id: report_id,
        schema_version: 1,
        created_at: Utc::now().to_rfc3339(),
        status: DreamingStatus::Proposed,
        summary,
        considered: inputs.len(),
        omitted: 0,
        inputs: Some(inputs),
        changes,
        decisions: Vec::new(),
        in_effect: None,
    };

    knowledge.dreaming().save(&report)?;
    Ok(())
}

fn build_dreaming_prompt(artifacts: &[KnowledgeArtifact]) -> String {
    let items: Vec<Value> = artifacts
        .iter()
        .map(|artifact| {
            json!({
                "id": artifact.id,
                "category": artifact.category.as_str(),
                "title": artifact.title,
                "status": artifact.status.as_str(),
                "body": without_user_notes(&artifact.body),
            })
        })
        .collect();

    format!(
        "Review these verified Knowledge artifacts and propose consolidation changes if needed:\n{}",
        serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_owned())
    )
}

fn parse_dreaming_changes(
    parsed: &Value,
    by_id: &HashMap<&str, &KnowledgeArtifact>,
) -> Vec<DreamingChange> {
    let Some(items) = parsed.get("changes").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::new();

    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(before) = by_id.get(id).copied() else {
            continue;
        };

        let mut after = before.clone();

        if let Some(title) = item.get("title").and_then(Value::as_str) {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                after.title = redact_text(trimmed);
            }
        }

        if let Some(body) = item.get("body").and_then(Value::as_str) {
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                after.body = redact_text(trimmed);
            }
        }

        after.body = with_user_notes(&after.body, before.user_confirmed_notes.as_deref());

        if let Some(status) = item.get("status").and_then(Value::as_str) {
            after.status = match status {
                "archived" => KnowledgeStatus::Archived,
                "needs_verification" => KnowledgeStatus::NeedsVerification,
                _ => KnowledgeStatus::Active,
            };
        }

        if artifact_fingerprint(&after) == artifact_fingerprint(before) {
            continue;
        }

        let reason = item
            .get("reason")
            .and_then(Value::as_str)
            .map(|r| redact_text(r.trim()))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| "Consolidated knowledge finding.".to_owned());

        out.push(DreamingChange {
            before: before.clone(),
            after,
            reason,
        });
    }

    out
}

pub(super) fn collect_text(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            ContentBlock::Image { .. }
            | ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolCall { .. }
            | ContentBlock::ToolResult { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("")
}
