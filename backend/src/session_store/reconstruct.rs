//! Reconstruct assistant UIMessages from settled chunks and persist run snapshots (R2-5m).
use super::domain::now_ms;
use super::error::SessionError;
use super::reconstruct_stream::StreamState;
use super::title::title_from_messages;
use super::types::{SessionMeta, SessionRecord, UpsertInput};
use super::SessionStore;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct RunSnapshot<'a> {
    pub chat_id: &'a str,
    pub run_id: &'a str,
    pub history: &'a [Value],
    pub events: &'a [Value],
    pub recovering: Option<&'a SessionMeta>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SaveRunOutcome {
    Skipped,
    Unchanged,
    Saved(Box<SessionRecord>),
}

/// Folds adjacent plain `text-delta` and `reasoning-delta` chunks with matching `id`
/// and no `providerMetadata`, matching `agent/src/web/runs/persistence.ts`.
pub fn fold_persistence_chunks(events: &[Value]) -> Vec<Value> {
    let mut folded = Vec::with_capacity(events.len());
    let mut index = 0;

    while index < events.len() {
        let chunk = &events[index];
        let Some(kind) = chunk.get("type").and_then(Value::as_str) else {
            folded.push(chunk.clone());
            index += 1;
            continue;
        };

        let is_delta = matches!(kind, "text-delta" | "reasoning-delta");
        let has_meta = chunk
            .get("providerMetadata")
            .is_some_and(|value| !value.is_null());

        if !is_delta || has_meta {
            folded.push(chunk.clone());
            index += 1;
            continue;
        }

        let part_id = chunk.get("id").and_then(Value::as_str);
        let mut combined = chunk
            .get("delta")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        while index + 1 < events.len() {
            let next = &events[index + 1];
            let same_kind = next.get("type").and_then(Value::as_str) == Some(kind);
            let same_id = next.get("id").and_then(Value::as_str) == part_id;
            let next_meta = next
                .get("providerMetadata")
                .is_some_and(|value| !value.is_null());

            if !same_kind || !same_id || next_meta {
                break;
            }

            if let Some(text) = next.get("delta").and_then(Value::as_str) {
                combined.push_str(text);
            }
            index += 1;
        }

        let mut merged = chunk.clone();
        if let Some(obj) = merged.as_object_mut() {
            obj.insert("delta".into(), Value::String(combined));
        }

        folded.push(merged);
        index += 1;
    }

    folded
}

/// Reconstructs the final assistant `UIMessage` snapshot from settled `UIMessageChunk` events,
/// matching AI SDK's `readUIMessageStream` behavior used by `persistence.ts`.
pub fn reconstruct_assistant_message(events: &[Value]) -> Option<Value> {
    let folded = fold_persistence_chunks(events);
    let mut state = StreamState::default();
    let mut last_snapshot: Option<Value> = None;

    for chunk in &folded {
        let Some(obj) = chunk.as_object() else {
            continue;
        };

        let Some(kind) = obj.get("type").and_then(Value::as_str) else {
            continue;
        };

        match state.apply_chunk(kind, obj) {
            Ok(true) => {
                if !state.id.is_empty() {
                    last_snapshot = Some(state.snapshot());
                }
            }
            Ok(false) => {}
            Err(()) => break,
        }
    }

    last_snapshot
}

/// Persists a settled run's reconstructed assistant message to `store`, preserving title
/// and timestamps when unchanged, updating the sidecar `savedRunId` marker during recovery,
/// and never overwriting a newer run or resurrecting a deleted chat.
pub async fn save_run_session(
    store: &SessionStore,
    run: &RunSnapshot<'_>,
) -> Result<SaveRunOutcome, SessionError> {
    let mut messages = run.history.to_vec();
    if let Some(assistant) = reconstruct_assistant_message(run.events) {
        messages.push(assistant);
    }

    let chat_id = run.chat_id.to_owned();
    let run_id = run.run_id.to_owned();
    let recovering = run.recovering.cloned();

    store
        .run_serialized(move |backend| {
            let Some(existing) = backend.load(&chat_id)? else {
                return Ok(SaveRunOutcome::Skipped);
            };

            if existing.server_run_id.as_deref() != Some(run_id.as_str()) {
                return Ok(SaveRunOutcome::Skipped);
            }

            if same_messages(&existing.messages, &messages) {
                if let Some(meta) = recovering.as_ref() {
                    if meta.id == existing.id
                        && meta.server_run_id.as_deref() == Some(run_id.as_str())
                    {
                        backend.remember_saved_run(meta)?;
                    }
                }
                return Ok(SaveRunOutcome::Unchanged);
            }

            let title = if existing.title == "New chat" {
                title_from_messages(&messages)
            } else {
                existing.title.clone()
            };

            let saved = backend.upsert(
                &UpsertInput {
                    id: chat_id,
                    title: Some(title),
                    messages,
                    server_run_id: Some(run_id),
                    responded: true,
                    ..Default::default()
                },
                now_ms(),
            )?;

            Ok(SaveRunOutcome::Saved(Box::new(saved)))
        })
        .await
}

fn same_messages(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(left, right)| {
            serde_json::to_string(left).ok() == serde_json::to_string(right).ok()
        })
}
