//! Provenance merging, title deduplication, and interaction revision hashing helpers.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::knowledge::types::{with_user_notes, KnowledgeArtifact};

/// Returns the recorded revision hash for `interaction_id` on `artifact`.
pub fn artifact_revision<'a>(
    artifact: &'a KnowledgeArtifact,
    interaction_id: &str,
) -> Option<&'a str> {
    artifact
        .source_revisions
        .as_ref()
        .and_then(|map| map.get(interaction_id).map(String::as_str))
        .or_else(|| {
            (artifact.source_interactions.len() == 1)
                .then_some(artifact.source_revision.as_deref())
                .flatten()
        })
}

pub(crate) fn merge_provenance(
    merged: &mut KnowledgeArtifact,
    existing: &KnowledgeArtifact,
    now: &str,
) {
    merged.id = existing.id.clone();

    if merged.created_at.is_empty() {
        merged.created_at = existing.created_at.clone();
    }

    merged.updated_at = now.to_owned();
    merged.last_verified_at = now.to_owned();

    let mut interactions: BTreeSet<String> = existing.source_interactions.iter().cloned().collect();
    interactions.extend(merged.source_interactions.iter().cloned());
    merged.source_interactions = interactions.into_iter().collect();

    let mut historical: BTreeSet<String> = existing
        .historical_source_interactions
        .iter()
        .cloned()
        .collect();
    historical.extend(merged.historical_source_interactions.iter().cloned());
    merged.historical_source_interactions = historical.into_iter().collect();

    let mut revisions = existing.source_revisions.clone().unwrap_or_default();

    if let Some(new_revs) = &merged.source_revisions {
        for (key, value) in new_revs {
            revisions.insert(key.clone(), value.clone());
        }
    }

    if !revisions.is_empty() {
        merged.source_revisions = Some(revisions);
    }

    if merged.user_confirmed_notes.is_none() && existing.user_confirmed_notes.is_some() {
        merged.user_confirmed_notes = existing.user_confirmed_notes.clone();
        merged.body = with_user_notes(&merged.body, merged.user_confirmed_notes.as_deref());
    }
}

pub(crate) fn titles_similar(left: &str, right: &str) -> bool {
    let a = title_tokens(left);
    let b = title_tokens(right);

    if a.is_empty() || b.is_empty() {
        return left.trim().eq_ignore_ascii_case(right.trim());
    }

    let shared = a.intersection(&b).count();

    if shared == a.len() && shared == b.len() {
        return true;
    }

    let denom = a.len().max(b.len()) as f64;
    shared >= 2 && (shared as f64 / denom) >= 0.75
}

pub(crate) fn compute_interaction_revisions(events: &[Value]) -> HashMap<String, String> {
    let mut attempts: HashMap<String, Vec<String>> = HashMap::new();
    let mut interaction_for_attempt: HashMap<String, String> = HashMap::new();
    let mut feedback: HashMap<String, Vec<String>> = HashMap::new();

    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("attempt_recorded") {
            continue;
        }

        let Some(att) = event.get("attempt") else {
            continue;
        };

        let (Some(att_id), Some(int_id)) = (
            att.get("attempt_id").and_then(Value::as_str),
            att.get("interaction_id").and_then(Value::as_str),
        ) else {
            continue;
        };

        attempts
            .entry(int_id.to_owned())
            .or_default()
            .push(att_id.to_owned());
        interaction_for_attempt.insert(att_id.to_owned(), int_id.to_owned());
    }

    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("feedback_recorded") {
            continue;
        }

        let Some(fb) = event.get("feedback") else {
            continue;
        };

        let (Some(att_id), Some(fb_id)) = (
            fb.get("attempt_id").and_then(Value::as_str),
            fb.get("feedback_id").and_then(Value::as_str),
        ) else {
            continue;
        };

        if let Some(int_id) = interaction_for_attempt.get(att_id) {
            feedback
                .entry(int_id.clone())
                .or_default()
                .push(fb_id.to_owned());
        }
    }

    attempts
        .into_iter()
        .map(|(int_id, att_ids)| {
            let fb_ids = feedback.remove(&int_id).unwrap_or_default();
            let payload = json!({ "attempts": att_ids, "feedback": fb_ids }).to_string();
            let digest = hex::encode(Sha256::digest(payload.as_bytes()));
            (int_id, digest)
        })
        .collect()
}

fn title_tokens(value: &str) -> BTreeSet<String> {
    let mut normalized = String::with_capacity(value.len() + 8);
    let mut prev: Option<char> = None;

    for ch in value.chars() {
        if let Some(p) = prev {
            if (p.is_ascii_lowercase() || p.is_ascii_digit()) && ch.is_ascii_uppercase() {
                normalized.push(' ');
            }
        }

        normalized.push(ch.to_ascii_lowercase());
        prev = Some(ch);
    }

    normalized
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|tok| tok.len() > 1)
        .filter(|tok| {
            !matches!(
                *tok,
                "the" | "and" | "for" | "how" | "what" | "where" | "with" | "from" | "code"
            )
        })
        .map(str::to_owned)
        .collect()
}
