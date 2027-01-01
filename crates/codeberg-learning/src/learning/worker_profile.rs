//! Profile extraction (`JobKind::ExtractProfile`) handler for `LearningWorker`.

use std::path::Path;

use chrono::Utc;
use codeberg_llm::{Message, ModelRequest, SystemBlock};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::io::{read_bytes_optional, write_json_atomic};
use crate::knowledge::extract_json::parse_model_json;
use crate::knowledge::redact::redact_text;

use super::events::interaction_history;
use super::queue_types::LearningJob;
use super::service::LearningRuntime;
use super::types::stable_id;
use super::worker::WorkerModel;
use super::worker_dreaming::collect_text;

const MAX_PROFILE_NOTES: usize = 40;
const PROFILE_SYSTEM: &str = "Extract reusable user working-style preferences from feedback reasons. \
Return ONLY JSON: {\"add\": [{\"kind\": \"preference\"|\"workflow\"|\"convention\"|\"context\"|\"project\"|\"reference\", \"statement\": string, \"evidence\": string}]}.";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProfileNoteRecord {
    id: String,
    kind: String,
    statement: String,
    evidence: String,
    source_interactions: Vec<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ProfileNotesFile {
    schema_version: u32,
    #[serde(default)]
    notes: Vec<ProfileNoteRecord>,
}

/// Extracts working-style profile notes from an interaction's feedback reasons.
pub(super) async fn run_extract_profile(
    runtime: &LearningRuntime,
    model: &WorkerModel,
    job: &LearningJob,
    cancel: CancellationToken,
) -> Result<(), LearningError> {
    let events = runtime.events.read_events()?;
    let history = interaction_history(&events, &job.interaction_id);
    let reasons: Vec<String> = history
        .feedback
        .iter()
        .filter_map(|fb| fb.reason.as_deref())
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned)
        .collect();

    if reasons.is_empty() {
        return Ok(());
    }

    let prompt = serde_json::to_string_pretty(&json!({
        "interaction_id": job.interaction_id,
        "feedback_reasons": reasons,
    }))
    .unwrap_or_else(|_| "{}".to_owned());

    let request = ModelRequest {
        target: model.target.clone(),
        system: vec![SystemBlock::new(PROFILE_SYSTEM)],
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
    let parsed = parse_model_json(&collect_text(&response.content), "profile")?;
    let Some(additions) = parsed.get("add").and_then(Value::as_array) else {
        return Ok(());
    };

    let mut file = read_profile_file(runtime.root());
    let now = Utc::now().to_rfc3339();
    let mut changed = false;

    for item in additions {
        let Some(statement) = item
            .get("statement")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .filter(|k| {
                matches!(
                    *k,
                    "preference" | "workflow" | "convention" | "context" | "project" | "reference"
                )
            })
            .unwrap_or("preference")
            .to_owned();
        let clean_statement = redact_text(statement);
        let evidence = item
            .get("evidence")
            .and_then(Value::as_str)
            .map(|e| redact_text(e.trim()))
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| reasons[0].clone());
        let id = stable_id("note", &[&kind, &clean_statement]);

        if file.notes.iter().any(|existing| existing.id == id) {
            continue;
        }

        file.notes.push(ProfileNoteRecord {
            id,
            kind,
            statement: clean_statement,
            evidence,
            source_interactions: vec![job.interaction_id.clone()],
            created_at: now.clone(),
            updated_at: now.clone(),
        });
        changed = true;
    }

    if changed {
        file.schema_version = 1;

        if file.notes.len() > MAX_PROFILE_NOTES {
            let drain = file.notes.len() - MAX_PROFILE_NOTES;
            file.notes.drain(0..drain);
        }

        write_json_atomic(runtime.root(), Path::new("profile/notes.json"), &file)?;
    }

    Ok(())
}

fn read_profile_file(root: &Path) -> ProfileNotesFile {
    let Ok(Some(bytes)) = read_bytes_optional(root, Path::new("profile/notes.json")) else {
        return ProfileNotesFile {
            schema_version: 1,
            notes: Vec::new(),
        };
    };

    serde_json::from_slice(&bytes).unwrap_or(ProfileNotesFile {
        schema_version: 1,
        notes: Vec::new(),
    })
}
