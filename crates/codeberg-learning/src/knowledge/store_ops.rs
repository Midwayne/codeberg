//! Store invalidation, duplicate superseding, and interaction revision log readers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::Value;

use crate::error::LearningError;
use crate::io::{read_jsonl_lines, resolve_contained_path};
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::store_dedup::{compute_interaction_revisions, titles_similar};
use crate::knowledge::types::{KnowledgeArtifact, KnowledgeStatus};

/// Marks any active artifact referencing `interaction_id` as `needs_verification`.
pub(crate) fn invalidate_interaction_artifacts(
    store: &KnowledgeStore,
    interaction_id: &str,
) -> Result<usize, LearningError> {
    let now = Utc::now().to_rfc3339();
    let mut updated = 0usize;

    for mut artifact in store.list()? {
        if artifact.status != KnowledgeStatus::Active
            || !artifact
                .source_interactions
                .iter()
                .any(|id| id == interaction_id)
        {
            continue;
        }

        artifact.status = KnowledgeStatus::NeedsVerification;
        artifact.updated_at = now.clone();
        store.save(&artifact)?;
        updated += 1;
    }

    Ok(updated)
}

/// Reads append-only event logs to compute per-interaction source revision hashes.
pub(crate) fn read_interaction_revisions(
    root: &Path,
) -> Result<HashMap<String, String>, LearningError> {
    let rel = PathBuf::from("events");
    let dir = resolve_contained_path(root, &rel)?;

    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let mut files = Vec::new();

    for entry in entries.flatten() {
        if let Ok(name) = entry.file_name().into_string() {
            if name.ends_with(".jsonl") {
                files.push(name);
            }
        }
    }

    files.sort();
    let mut events = Vec::new();

    for file in files {
        events.extend(read_jsonl_lines::<Value>(root, &rel.join(file))?);
    }

    Ok(compute_interaction_revisions(&events))
}

/// Archives active near-duplicate artifacts in the same category as `saved`.
pub(crate) fn supersede_similar_artifacts(
    store: &KnowledgeStore,
    saved: &KnowledgeArtifact,
    now: &str,
) -> Result<(), LearningError> {
    if saved.status != KnowledgeStatus::Active {
        return Ok(());
    }

    for mut other in store.list_category(saved.category)? {
        if other.id == saved.id
            || other.slug == saved.slug
            || other.status != KnowledgeStatus::Active
        {
            continue;
        }

        if titles_similar(&other.title, &saved.title) {
            other.status = KnowledgeStatus::Archived;
            other.merged_into = Some(saved.id.clone());
            other.updated_at = now.to_owned();
            store.save(&other)?;
        }
    }

    Ok(())
}
