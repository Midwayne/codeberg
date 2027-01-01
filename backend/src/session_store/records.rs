//! Record/metadata projections and message-pin helpers shared across backends.
use super::types::{SessionMeta, SessionRecord, SessionSummary};
use serde_json::Value;
use std::collections::HashSet;

pub(crate) fn count_turns(messages: &[Value]) -> usize {
    messages
        .iter()
        .filter(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        .count()
}

pub(crate) fn meta_of(record: &SessionRecord) -> SessionMeta {
    SessionMeta {
        id: record.id.clone(),
        title: record.title.clone(),
        title_edited: record.title_edited,
        titled_questions: record.titled_questions.clone(),
        created_at: record.created_at,
        updated_at: record.updated_at,
        turns: count_turns(&record.messages),
        parent_id: record.parent_id.clone(),
        server_run_id: record.server_run_id.clone(),
        pinned: record.pinned,
        archived: record.archived,
        responded_at: record.responded_at,
        read_at: record.read_at,
        model: record.model.clone(),
        pinned_message_ids: record.pinned_message_ids.clone(),
    }
}

pub(crate) fn record_from_meta(meta: SessionMeta, messages: Vec<Value>) -> SessionRecord {
    SessionRecord {
        id: meta.id,
        title: meta.title,
        title_edited: meta.title_edited,
        titled_questions: meta.titled_questions,
        created_at: meta.created_at,
        updated_at: meta.updated_at,
        messages,
        parent_id: meta.parent_id,
        server_run_id: meta.server_run_id,
        pinned: meta.pinned,
        archived: meta.archived,
        responded_at: meta.responded_at,
        read_at: meta.read_at,
        model: meta.model,
        pinned_message_ids: meta.pinned_message_ids,
    }
}

pub(crate) fn summary_of(meta: &SessionMeta) -> SessionSummary {
    let unread = (meta.responded_at.unwrap_or(0) > meta.read_at.unwrap_or(0)).then_some(true);
    let parent_id = meta.parent_id.clone().filter(|id| !id.is_empty());

    SessionSummary {
        id: meta.id.clone(),
        title: meta.title.clone(),
        updated_at: meta.updated_at,
        turns: meta.turns,
        parent_id,
        pinned: meta.pinned == Some(true),
        archived: meta.archived == Some(true),
        unread,
    }
}

pub(crate) fn kept_pins(existing: Option<&[String]>, messages: &[Value]) -> Option<Vec<String>> {
    let present: HashSet<&str> = messages
        .iter()
        .filter_map(|message| message.get("id").and_then(Value::as_str))
        .collect();

    let kept: Vec<String> = existing
        .unwrap_or(&[])
        .iter()
        .filter(|id| present.contains(id.as_str()))
        .cloned()
        .collect();

    (!kept.is_empty()).then_some(kept)
}

pub(crate) fn with_message_pin(
    existing: Option<&[String]>,
    message_id: &str,
    pinned: bool,
) -> Option<Vec<String>> {
    let mut pins: Vec<String> = existing
        .unwrap_or(&[])
        .iter()
        .filter(|id| id.as_str() != message_id)
        .cloned()
        .collect();

    if pinned {
        pins.push(message_id.to_owned());
    }

    (!pins.is_empty()).then_some(pins)
}
