//! Append-only daily JSONL event store matching `local_views::learning::events`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::json;
use sha2::{Digest, Sha256};

use crate::error::LearningError;
use crate::io::{append_jsonl_line, read_jsonl_lines, resolve_contained_path};

use super::types::{AttemptRecord, FeedbackRecord, LearningEvent};

/// Attempts and feedback belonging to one logical interaction.
#[derive(Debug, Clone, Default)]
pub struct InteractionHistory {
    pub attempts: Vec<AttemptRecord>,
    pub feedback: Vec<FeedbackRecord>,
}

/// Thread-safe append-only store backed by `<learning_root>/events/<YYYY-MM-DD>.jsonl`.
#[derive(Clone)]
pub struct EventStore {
    root: PathBuf,
    write_lock: Arc<Mutex<()>>,
}

impl EventStore {
    /// Creates an event store rooted at `learning_root`.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Returns the learning root directory path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads all events across `<learning_root>/events/*.jsonl` in sorted filename order.
    pub fn read_events(&self) -> Result<Vec<LearningEvent>, LearningError> {
        let dir = resolve_contained_path(&self.root, Path::new("events"))?;

        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(LearningError::Storage(err.to_string())),
        };

        let mut files: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".jsonl"))
            .collect();

        files.sort();

        let mut events = Vec::new();

        for file in files {
            let rel = Path::new("events").join(&file);
            let lines = read_jsonl_lines::<LearningEvent>(&self.root, &rel)?;
            events.extend(lines);
        }

        Ok(events)
    }

    /// Appends one event durably to the UTC date partition `<YYYY-MM-DD>.jsonl`.
    pub fn append_event(&self, event: &LearningEvent) -> Result<(), LearningError> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| LearningError::Storage("event store lock poisoned".into()))?;

        let date = event.timestamp().get(..10).unwrap_or("1970-01-01");
        let rel = Path::new("events").join(format!("{date}.jsonl"));

        append_jsonl_line(&self.root, &rel, event)
    }
}

/// Computes effective feedback per `attempt_id`, matching `local_views::learning::events`.
pub fn effective_feedback(events: &[LearningEvent]) -> HashMap<String, FeedbackRecord> {
    let mut current: HashMap<String, FeedbackRecord> = HashMap::new();

    for event in events {
        let LearningEvent::FeedbackRecorded { feedback, .. } = event else {
            continue;
        };

        let replace = current
            .get(&feedback.attempt_id)
            .is_none_or(|prev| feedback.timestamp >= prev.timestamp);

        if replace {
            current.insert(feedback.attempt_id.clone(), feedback.clone());
        }
    }

    current
}

/// Computes the source revision SHA-256 matching `local_views::learning::events::interaction_revisions`.
pub fn source_revision(attempts: &[AttemptRecord], feedback: &[FeedbackRecord]) -> String {
    let attempt_ids: Vec<&str> = attempts.iter().map(|a| a.attempt_id.as_str()).collect();
    let feedback_ids: Vec<&str> = feedback.iter().map(|f| f.feedback_id.as_str()).collect();

    source_revision_ids(&attempt_ids, &feedback_ids)
}

/// Computes per-interaction source revision hashes from an event log.
pub fn interaction_revisions(events: &[LearningEvent]) -> HashMap<String, String> {
    let mut attempts: HashMap<String, Vec<&str>> = HashMap::new();
    let mut interaction_for_attempt: HashMap<&str, &str> = HashMap::new();
    let mut feedback: HashMap<&str, Vec<&str>> = HashMap::new();

    for event in events {
        if let LearningEvent::AttemptRecorded { attempt, .. } = event {
            attempts
                .entry(attempt.interaction_id.clone())
                .or_default()
                .push(attempt.attempt_id.as_str());

            interaction_for_attempt
                .insert(attempt.attempt_id.as_str(), attempt.interaction_id.as_str());
        }
    }

    for event in events {
        if let LearningEvent::FeedbackRecorded { feedback: fb, .. } = event {
            if let Some(int_id) = interaction_for_attempt.get(fb.attempt_id.as_str()) {
                feedback
                    .entry(*int_id)
                    .or_default()
                    .push(fb.feedback_id.as_str());
            }
        }
    }

    attempts
        .into_iter()
        .map(|(int_id, att_ids)| {
            let fb_ids = feedback.remove(int_id.as_str()).unwrap_or_default();
            let digest = source_revision_ids(&att_ids, &fb_ids);
            (int_id, digest)
        })
        .collect()
}

/// Extracts all attempts and feedback associated with one `interaction_id` in log order.
pub fn interaction_history(events: &[LearningEvent], interaction_id: &str) -> InteractionHistory {
    let mut history = InteractionHistory::default();
    let mut attempt_ids: HashSet<&str> = HashSet::new();

    for event in events {
        if let LearningEvent::AttemptRecorded { attempt, .. } = event {
            if attempt.interaction_id == interaction_id {
                attempt_ids.insert(attempt.attempt_id.as_str());
                history.attempts.push((**attempt).clone());
            }
        }
    }

    for event in events {
        if let LearningEvent::FeedbackRecorded { feedback, .. } = event {
            if attempt_ids.contains(feedback.attempt_id.as_str()) {
                history.feedback.push(feedback.clone());
            }
        }
    }

    history
}

fn source_revision_ids(attempt_ids: &[&str], feedback_ids: &[&str]) -> String {
    let payload = json!({
        "attempts": attempt_ids,
        "feedback": feedback_ids,
    })
    .to_string();

    hex::encode(Sha256::digest(payload.as_bytes()))
}
