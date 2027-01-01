//! Pure session domain transitions shared between JSON and SQLite backends.
pub(crate) use super::records::{meta_of, record_from_meta, summary_of, with_message_pin};

use super::records::kept_pins;
use super::title::title_transcript;
use super::types::{ModelSelection, SessionMeta, SessionPatch, SessionRecord, UpsertInput};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) enum UpsertPlan {
    KeepExisting(SessionRecord),
    Save {
        record: SessionRecord,
        responded: bool,
    },
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn build_upsert_plan(
    existing: Option<&SessionRecord>,
    input: &UpsertInput,
    now_ms: i64,
) -> UpsertPlan {
    if let Some(current) = existing {
        if current.server_run_id.is_some() && input.server_run_id.is_none() {
            return match &input.model {
                None => UpsertPlan::KeepExisting(current.clone()),
                Some(model) => {
                    let mut updated = current.clone();
                    updated.model = model.clone();

                    UpsertPlan::Save {
                        record: updated,
                        responded: false,
                    }
                }
            };
        }
    }

    let model = resolve_model(
        existing.and_then(|record| record.model.as_ref()),
        input.model.as_ref(),
    );
    let title_edited = existing
        .and_then(|record| record.title_edited)
        .filter(|&edited| edited);

    let title = if title_edited == Some(true) {
        existing.map_or_else(|| "New chat".to_owned(), |record| record.title.clone())
    } else {
        input
            .title
            .clone()
            .or_else(|| existing.map(|record| record.title.clone()))
            .unwrap_or_else(|| "New chat".to_owned())
    };

    let parent_id = input
        .parent_id
        .clone()
        .or_else(|| existing.and_then(|record| record.parent_id.clone()))
        .filter(|id| !id.is_empty());

    let responded_at = if input.responded {
        Some(now_ms)
    } else {
        existing.and_then(|record| record.responded_at)
    };

    let record = SessionRecord {
        id: input.id.clone(),
        title,
        title_edited,
        titled_questions: existing.and_then(|record| record.titled_questions.clone()),
        created_at: existing.map_or(now_ms, |record| record.created_at),
        updated_at: now_ms,
        messages: input.messages.clone(),
        parent_id,
        server_run_id: input.server_run_id.clone(),
        pinned: Some(existing.is_some_and(|record| record.pinned == Some(true))),
        archived: Some(existing.is_some_and(|record| record.archived == Some(true))),
        responded_at,
        read_at: existing.and_then(|record| record.read_at),
        model,
        pinned_message_ids: kept_pins(
            existing.and_then(|record| record.pinned_message_ids.as_deref()),
            &input.messages,
        ),
    };

    UpsertPlan::Save {
        record,
        responded: input.responded,
    }
}

pub(crate) fn apply_patch_meta(
    meta: &SessionMeta,
    patch: &SessionPatch,
    now_ms: i64,
) -> SessionMeta {
    let mut updated = meta.clone();

    if let Some(pinned) = patch.pinned {
        updated.pinned = Some(pinned);
    }

    if let Some(archived) = patch.archived {
        updated.archived = Some(archived);
    }

    if let Some(title) = &patch.title {
        updated.title = title.clone();
        updated.title_edited = Some(true);
    }

    if patch.read {
        updated.read_at = Some(now_ms.max(updated.responded_at.unwrap_or(0)));
    }

    if let Some(model) = &patch.model {
        updated.model = model.clone();
    }

    updated
}

pub(crate) fn apply_patch_record(
    record: &SessionRecord,
    patch: &SessionPatch,
    now_ms: i64,
) -> SessionRecord {
    let patched = apply_patch_meta(&meta_of(record), patch, now_ms);
    record_from_meta(patched, record.messages.clone())
}

pub(crate) fn apply_retitle_record(
    record: &SessionRecord,
    title: &str,
    run_id: &str,
    questions: &str,
) -> Option<SessionRecord> {
    if record.title_edited == Some(true) {
        return None;
    }

    let matches_run = record.server_run_id.as_deref() == Some(run_id);
    let matches_questions = sha256_hex(title_transcript(&record.messages).as_bytes()) == questions;

    if !matches_run && !matches_questions {
        return None;
    }

    if record.title == title && record.titled_questions.as_deref() == Some(questions) {
        return None;
    }

    let mut updated = record.clone();
    updated.title = title.to_owned();
    updated.titled_questions = Some(questions.to_owned());

    Some(updated)
}

fn resolve_model(
    existing: Option<&ModelSelection>,
    incoming: Option<&Option<ModelSelection>>,
) -> Option<ModelSelection> {
    match incoming {
        Some(None) => None,
        Some(Some(selected)) => Some(selected.clone()),
        None => existing.cloned(),
    }
}
