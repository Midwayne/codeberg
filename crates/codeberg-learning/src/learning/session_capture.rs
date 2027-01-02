//! Session message capture producing `attempt_recorded` events matching `store/session.ts`.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::LearningError;

use super::events::{effective_feedback, EventStore};
use super::redact::{redact_secrets, redact_str};
use super::trajectory::extract_trajectory;
use super::types::{
    now_rfc3339, stable_id, AttemptRecord, AttemptTokenUsage, LearningEvent, RepositoryVersion,
    TrajectoryStep,
};

/// Captures any new assistant answers from a saved session into `events/*.jsonl`.
pub fn record_session(
    store: &EventStore,
    conversation_id: &str,
    messages: &[Value],
    repositories: &[RepositoryVersion],
) -> Result<Vec<AttemptRecord>, LearningError> {
    record_session_with_parent(store, conversation_id, messages, repositories, None)
}

/// Captures any new assistant answers from a saved session, linking initial turns to `parent_id`.
pub fn record_session_with_parent(
    store: &EventStore,
    conversation_id: &str,
    messages: &[Value],
    repositories: &[RepositoryVersion],
    parent_id: Option<&str>,
) -> Result<Vec<AttemptRecord>, LearningError> {
    let events = store.read_events()?;
    let mut existing: HashSet<String> = events
        .iter()
        .filter_map(|event| match event {
            LearningEvent::AttemptRecorded { attempt, .. } => Some(attempt.attempt_id.clone()),
            LearningEvent::FeedbackRecorded { .. } => None,
        })
        .collect();

    let feedback = effective_feedback(&events);
    let mut interaction_id = String::new();
    let mut parent_interaction: Option<String> = parent_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let mut previous_attempt: Option<String> = None;
    let mut last_user: Option<&Value> = None;
    let mut recorded = Vec::new();

    for message in messages {
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");

        if role == "user" {
            let query = message_text(message);
            let prior_rating = previous_attempt
                .as_deref()
                .and_then(|id| feedback.get(id))
                .map(|fb| fb.rating);
            let continues = !interaction_id.is_empty()
                && (prior_rating.is_some_and(|r| r < 3) || starts_with_correction(query.trim()));

            if !continues {
                if !interaction_id.is_empty() {
                    parent_interaction = Some(interaction_id.clone());
                }

                let msg_id = message.get("id").and_then(Value::as_str).unwrap_or("");
                interaction_id = stable_id("interaction", &[conversation_id, msg_id]);
            }

            last_user = Some(message);
            continue;
        }

        if role != "assistant" || interaction_id.is_empty() {
            continue;
        }

        let Some(user_msg) = last_user else {
            continue;
        };

        let attempt = build_attempt(
            conversation_id,
            &interaction_id,
            parent_interaction.as_deref(),
            user_msg,
            message,
            repositories,
        );
        previous_attempt = Some(attempt.attempt_id.clone());

        if !existing.insert(attempt.attempt_id.clone()) {
            continue;
        }

        let event = LearningEvent::AttemptRecorded {
            event_id: Uuid::new_v4().to_string(),
            timestamp: attempt.timestamp.clone(),
            attempt: Box::new(attempt.clone()),
        };
        store.append_event(&event)?;
        recorded.push(attempt);
    }

    Ok(recorded)
}

fn build_attempt(
    conversation_id: &str,
    interaction_id: &str,
    parent_interaction: Option<&str>,
    user_msg: &Value,
    assistant_msg: &Value,
    repositories: &[RepositoryVersion],
) -> AttemptRecord {
    let msg_id = assistant_msg
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let raw_parts = assistant_msg.get("parts").cloned().unwrap_or(Value::Null);
    let snapshot_json = redact_secrets(&raw_parts).to_string();
    let snapshot_hash = hex::encode(Sha256::digest(snapshot_json.as_bytes()));
    let attempt_id = stable_id("attempt", &[conversation_id, msg_id, &snapshot_hash]);

    let query = redact_str(&message_text(user_msg));
    let traj = extract_trajectory(assistant_msg);
    let mut steps = vec![TrajectoryStep {
        kind: "user".to_owned(),
        text: Some(query.clone()),
        tool: None,
        tool_call_id: None,
        payload: None,
        timestamp: None,
    }];
    steps.extend(traj.steps);

    let meta = assistant_msg.get("metadata").and_then(Value::as_object);
    let model = meta
        .and_then(|m| m.get("model"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let latency_ms = meta
        .and_then(|m| m.get("latencyMs"))
        .and_then(Value::as_u64);
    let token_usage = meta
        .and_then(|m| m.get("usage"))
        .and_then(Value::as_object)
        .map(|u| AttemptTokenUsage {
            input: u
                .get("inputTokens")
                .or_else(|| u.get("promptTokens"))
                .and_then(Value::as_u64),
            output: u
                .get("outputTokens")
                .or_else(|| u.get("completionTokens"))
                .and_then(Value::as_u64),
            retrieved: None,
        });

    AttemptRecord {
        conversation_id: conversation_id.to_owned(),
        interaction_id: interaction_id.to_owned(),
        parent_interaction_id: parent_interaction.map(str::to_owned),
        attempt_id,
        assistant_message_id: msg_id.to_owned(),
        timestamp: now_rfc3339(),
        user_query: query,
        answer: redact_str(&traj.answer),
        repositories: repositories.to_vec(),
        search_queries: traj.search_queries,
        retrieved_results: traj.retrieved_results,
        files_inspected: traj.files_inspected,
        symbols_inspected: traj.symbols_inspected,
        tools_invoked: traj.tools_invoked,
        evidence_used: traj.evidence_used,
        trajectory: Some(steps),
        model,
        token_usage,
        latency_ms,
        available_tools: meta_string_vec(meta, "availableTools"),
        tool_versions: meta_string_map(meta, "toolVersions"),
    }
}

fn meta_string_vec(meta: Option<&Map<String, Value>>, key: &str) -> Option<Vec<String>> {
    meta?
        .get(key)?
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn meta_string_map(
    meta: Option<&Map<String, Value>>,
    key: &str,
) -> Option<BTreeMap<String, String>> {
    meta?
        .get(key)?
        .as_object()?
        .iter()
        .map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

fn message_text(message: &Value) -> String {
    let Some(parts) = message.get("parts").and_then(Value::as_array) else {
        return String::new();
    };

    parts
        .iter()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn starts_with_correction(query: &str) -> bool {
    let lower = query.to_ascii_lowercase();
    [
        "no",
        "actually",
        "i meant",
        "that's not",
        "that is not",
        "but",
    ]
    .iter()
    .any(|prefix| {
        lower.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty() || !rest.chars().next().is_some_and(char::is_alphanumeric)
        })
    })
}
