//! Feedback validation, persistence, superseding, and conversation lookup helpers.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::error::LearningError;

use super::events::{effective_feedback, EventStore};
use super::redact::redact_str;
use super::types::{
    is_valid_session_id, now_rfc3339, AttemptRecord, FeedbackRecord, LearningEvent, FEEDBACK_LABELS,
};

pub use super::session_capture::{record_session, record_session_with_parent};

/// Input payload for recording feedback against an assistant message.
#[derive(Debug, Clone)]
pub struct FeedbackSubmission {
    pub conversation_id: String,
    pub message_id: String,
    pub rating: u8,
    pub label: String,
    pub reason: Option<String>,
}

/// Validates integer rating (`0..=3`) and exact matching label from `FEEDBACK_LABELS`.
pub fn validate_feedback(rating: u8, label: &str) -> Result<&'static str, LearningError> {
    let Some(expected) = FEEDBACK_LABELS.get(rating as usize) else {
        return Err(LearningError::InvalidInput("invalid feedback".into()));
    };

    if *expected != label {
        return Err(LearningError::InvalidInput("invalid feedback".into()));
    }

    Ok(*expected)
}

/// Records a feedback event against an existing `attempt_id`, superseding any prior rating.
pub fn record_feedback(
    store: &EventStore,
    attempt_id: &str,
    rating: u8,
    label: &str,
    reason: Option<&str>,
    supersedes_feedback_id: Option<&str>,
) -> Result<FeedbackRecord, LearningError> {
    let canonical_label = validate_feedback(rating, label)?;
    let events = store.read_events()?;

    let exists = events.iter().any(|event| {
        matches!(
            event,
            LearningEvent::AttemptRecorded { attempt, .. } if attempt.attempt_id == attempt_id
        )
    });

    if !exists {
        return Err(LearningError::NotFound(format!(
            "attempt not found: {attempt_id}"
        )));
    }

    let prior = effective_feedback(&events);
    let supersedes = supersedes_feedback_id
        .map(str::to_owned)
        .or_else(|| prior.get(attempt_id).map(|fb| fb.feedback_id.clone()));

    let clean_reason = reason
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(redact_str);

    let feedback = FeedbackRecord {
        feedback_id: Uuid::new_v4().to_string(),
        attempt_id: attempt_id.to_owned(),
        timestamp: now_rfc3339(),
        rating,
        label: canonical_label.to_owned(),
        reason: clean_reason,
        supersedes_feedback_id: supersedes,
    };

    let event = LearningEvent::FeedbackRecorded {
        event_id: Uuid::new_v4().to_string(),
        timestamp: feedback.timestamp.clone(),
        feedback: feedback.clone(),
    };

    store.append_event(&event)?;

    Ok(feedback)
}

/// Finds the latest attempt for `(conversation_id, message_id)` and persists feedback on it.
pub fn feedback_for_message(
    store: &EventStore,
    submission: &FeedbackSubmission,
) -> Result<(FeedbackRecord, String), LearningError> {
    if !is_valid_session_id(&submission.conversation_id) || submission.message_id.is_empty() {
        return Err(LearningError::InvalidInput("invalid feedback".into()));
    }

    let events = store.read_events()?;
    let target = events
        .iter()
        .filter_map(|event| match event {
            LearningEvent::AttemptRecorded { attempt, .. } => Some(attempt),
            LearningEvent::FeedbackRecorded { .. } => None,
        })
        .rfind(|attempt| {
            attempt.conversation_id == submission.conversation_id
                && attempt.assistant_message_id == submission.message_id
        })
        .ok_or_else(|| {
            LearningError::NotFound(
                "attempt not found; wait for the conversation to finish saving".into(),
            )
        })?;

    let feedback = record_feedback(
        store,
        &target.attempt_id,
        submission.rating,
        &submission.label,
        submission.reason.as_deref(),
        None,
    )?;

    Ok((feedback, target.interaction_id.clone()))
}

/// Returns current effective feedback per assistant message ID for a conversation.
pub fn conversation_feedback(
    store: &EventStore,
    conversation_id: &str,
    message_id: Option<&str>,
) -> Result<Value, LearningError> {
    if !is_valid_session_id(conversation_id) || message_id == Some("") {
        return Err(LearningError::InvalidInput("invalid attempt".into()));
    }

    let events = store.read_events()?;
    let current = effective_feedback(&events);
    let mut attempts_by_id: HashMap<&str, &AttemptRecord> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();

    for event in &events {
        if let LearningEvent::AttemptRecorded { attempt, .. } = event {
            let id = attempt.attempt_id.as_str();

            if !attempts_by_id.contains_key(id) {
                order.push(id);
            }

            attempts_by_id.insert(id, attempt);
        }
    }

    let mut latest_per_message: BTreeMap<String, &AttemptRecord> = BTreeMap::new();

    for id in order {
        let attempt = attempts_by_id[id];

        if attempt.conversation_id == conversation_id {
            latest_per_message.insert(attempt.assistant_message_id.clone(), attempt);
        }
    }

    let mut ratings = Map::new();

    for (msg_id, attempt) in latest_per_message {
        if let Some(fb) = current.get(&attempt.attempt_id) {
            let serialized =
                serde_json::to_value(fb).map_err(|err| LearningError::Storage(err.to_string()))?;
            ratings.insert(msg_id, serialized);
        }
    }

    match message_id {
        Some(target) => Ok(ratings.remove(target).unwrap_or(Value::Null)),
        None => Ok(Value::Object(ratings)),
    }
}
