//! Transcript persistence and chat-scoped session recovery inside `ContextStore`.

use std::path::PathBuf;

use codeberg_llm::Message;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::context::ContextStore;

use super::config::SubagentError;
use super::report::SubagentStatus;
use super::roles::SubagentRole;
use super::store::SubagentSession;

/// On-disk transcript JSON written under `<context_root>/subagents/<agent_id>.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTranscript {
    pub id: String,
    pub chat: String,

    #[serde(rename = "type")]
    pub role: SubagentRole,

    pub description: String,
    pub messages: Vec<Message>,

    #[serde(default)]
    pub depth: usize,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<SubagentStatus>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Validates that `id` matches the `sa_<16 lowercase hex>` shape emitted by `SubagentStore`.
pub fn is_valid_agent_id(id: &str) -> bool {
    let Some(hex) = id.strip_prefix("sa_") else {
        return false;
    };

    hex.len() == 16
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Detects 32-hex background job IDs sometimes confused with subagent IDs.
pub fn is_job_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Returns the relative path inside `ContextStore` for `id`.
pub fn transcript_rel_path(id: &str) -> String {
    format!("subagents/{id}.json")
}

/// Persists a subagent session transcript tagged with its owning `chat_id`.
pub async fn save_transcript(
    context: &ContextStore,
    session: &SubagentSession,
    chat_id: Option<&str>,
    status: Option<SubagentStatus>,
    error: Option<String>,
) -> Result<PathBuf, SubagentError> {
    if !is_valid_agent_id(&session.id) {
        return Err(SubagentError::InvalidInput(format!(
            "Invalid subagent ID for transcript: {}",
            session.id
        )));
    }

    let saved = SavedTranscript {
        id: session.id.clone(),
        chat: chat_id.unwrap_or("").to_owned(),
        role: session.role.clone(),
        description: session.description.clone(),
        messages: session.messages.clone(),
        depth: session.depth,
        status,
        error,
    };

    let body = serde_json::to_string(&saved)
        .map_err(|err| SubagentError::Transcript(format!("cannot serialize transcript: {err}")))?;

    context
        .write_rel(&transcript_rel_path(&session.id), &body)
        .await
        .map_err(|err| SubagentError::Transcript(err.to_string()))
}

/// Restores a saved transcript from `ContextStore` only if it belongs to `chat_id`.
pub async fn restore_session(
    context: &ContextStore,
    id: &str,
    chat_id: Option<&str>,
) -> Option<SubagentSession> {
    if !is_valid_agent_id(id) {
        return None;
    }

    let rel = transcript_rel_path(id);
    let abs = context.resolve(&rel)?;
    let raw = fs::read_to_string(abs).await.ok()?;
    let saved: SavedTranscript = serde_json::from_str(&raw).ok()?;

    if saved.id != id || saved.chat != chat_id.unwrap_or("") {
        return None;
    }

    Some(SubagentSession {
        id: saved.id,
        role: saved.role,
        description: saved.description,
        messages: saved.messages,
        busy: false,
        depth: saved.depth,
    })
}

/// Builds an actionable error explaining why `id` could not be resolved in this chat.
pub fn unknown_subagent_error(id: &str) -> SubagentError {
    if is_job_id(id) {
        return SubagentError::UnknownSubagent(format!(
            "{id} is a background job ID, not an agent_id. Agent IDs start with \"sa_\" and \
             appear in each report; read them with background_tool_status."
        ));
    }

    SubagentError::UnknownSubagent(format!(
        "Unknown subagent {id} in this chat. Use an agent_id from a report in this chat, or \
         start a new subagent with run_subagents."
    ))
}
