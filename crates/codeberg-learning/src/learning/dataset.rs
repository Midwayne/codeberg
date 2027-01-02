//! Dataset store managing candidate extraction, review promotion, dismissal, and split isolation.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::error::LearningError;
use crate::io::read_json_optional;

use super::dataset_io::{list_bucket, rel_path, write_json_immutable};
use super::dataset_types::{
    example_files, same_task_family, validate_review, Confidence, DatasetBucket, DatasetExample,
    DatasetKind, DatasetReview, Provenance, EXTRACTION_VERSION,
};
use super::events::{effective_feedback, interaction_history, interaction_revisions, EventStore};
use super::extract::extract_examples;
use super::redact::redact_secrets;
use super::types::{is_valid_hex_id, now_rfc3339};

/// Thread-safe dataset store backed by `<learning_root>/datasets/{candidates,training,eval,dismissed}/`.
#[derive(Clone)]
pub struct DatasetStore {
    events: EventStore,
    promotion_lock: Arc<Mutex<()>>,
}

impl DatasetStore {
    /// Creates a dataset store paired with `events`.
    pub fn new(events: EventStore) -> Self {
        Self {
            events,
            promotion_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Returns the learning root directory path.
    pub fn root(&self) -> &Path {
        self.events.root()
    }

    /// Extracts candidates for `interaction_id` and persists new candidate JSON files immutably.
    pub fn extract(
        &self,
        interaction_id: &str,
        enabled_kinds: Option<&BTreeMap<String, bool>>,
    ) -> Result<Vec<DatasetExample>, LearningError> {
        let all_events = self.events.read_events()?;
        let history = interaction_history(&all_events, interaction_id);
        let grades = effective_feedback(&all_events);

        let examples: Vec<DatasetExample> = extract_examples(
            interaction_id,
            &history.attempts,
            &history.feedback,
            &grades,
        )
        .into_iter()
        .filter(|example| {
            enabled_kinds
                .and_then(|map| map.get(example.kind.as_str()).copied())
                .unwrap_or(true)
        })
        .collect();

        for example in &examples {
            let rel = rel_path(DatasetBucket::Candidates, &example.id);
            write_json_immutable(self.root(), &rel, example)?;
        }

        Ok(examples)
    }

    /// Lists all valid dataset examples inside `bucket`.
    pub fn list(&self, bucket: DatasetBucket) -> Result<Vec<DatasetExample>, LearningError> {
        list_bucket(self.root(), bucket)
    }

    /// Lists active (non-stale, current `EXTRACTION_VERSION`) examples in `training` or `eval`.
    pub fn active(&self, split: DatasetBucket) -> Result<Vec<DatasetExample>, LearningError> {
        let events = self.events.read_events()?;
        let revisions = interaction_revisions(&events);

        let rows = self
            .list(split)?
            .into_iter()
            .filter(|row| {
                row.extraction_version == EXTRACTION_VERSION
                    && revisions.get(&row.source_interaction_id) == Some(&row.source_revision)
            })
            .collect();

        Ok(rows)
    }

    /// Reads one candidate example by ID after verifying `example-<24 hex>`.
    pub fn get_candidate(&self, id: &str) -> Result<Option<DatasetExample>, LearningError> {
        if !is_valid_hex_id(id, "example-") {
            return Err(LearningError::InvalidInput("invalid example id".into()));
        }

        let rel = rel_path(DatasetBucket::Candidates, id);
        read_json_optional(self.root(), &rel)
    }

    /// Promotes a fresh candidate into `training` or `eval` with review provenance and optional oracle.
    pub fn promote(
        &self,
        id: &str,
        split: DatasetBucket,
        provenance: Provenance,
        oracle: Option<Value>,
    ) -> Result<DatasetExample, LearningError> {
        if !matches!(split, DatasetBucket::Training | DatasetBucket::Eval) {
            return Err(LearningError::InvalidInput(
                "invalid review decision".into(),
            ));
        }

        let example = self
            .get_candidate(id)?
            .ok_or_else(|| LearningError::NotFound("candidate not found".into()))?;

        self.ensure_fresh(&example)?;
        validate_review(&example, split, provenance, oracle.as_ref())?;

        let _guard = self.lock_promotions()?;
        self.ensure_unreserved(&example, split)?;

        let mut promoted = example;
        promoted.state = split.as_str().to_owned();
        promoted.review = Some(DatasetReview {
            provenance,
            timestamp: now_rfc3339(),
            oracle: oracle.map(|v| redact_secrets(&v)),
        });

        if split == DatasetBucket::Eval {
            promoted.confidence = Confidence::Verified;
            promoted.provenance = provenance;
        }

        let raw = serde_json::to_value(&promoted)
            .map_err(|err| LearningError::Storage(err.to_string()))?;
        let redacted: DatasetExample = serde_json::from_value(redact_secrets(&raw))
            .map_err(|err| LearningError::Storage(err.to_string()))?;

        let rel = rel_path(split, id);

        if !write_json_immutable(self.root(), &rel, &redacted)? {
            return Err(LearningError::Conflict("already promoted".into()));
        }

        Ok(redacted)
    }

    /// Dismisses a fresh candidate so it is excluded from training and evaluation.
    pub fn dismiss(&self, id: &str) -> Result<DatasetExample, LearningError> {
        let example = self
            .get_candidate(id)?
            .ok_or_else(|| LearningError::NotFound("candidate not found".into()))?;

        self.ensure_fresh(&example)?;

        let _guard = self.lock_promotions()?;

        for bucket in [
            DatasetBucket::Training,
            DatasetBucket::Eval,
            DatasetBucket::Dismissed,
        ] {
            if self.list(bucket)?.iter().any(|row| row.id == id) {
                return Err(LearningError::Conflict("already reviewed".into()));
            }
        }

        let mut dismissed = example;
        dismissed.state = DatasetBucket::Dismissed.as_str().to_owned();
        dismissed.review = Some(DatasetReview {
            provenance: Provenance::UserConfirmed,
            timestamp: now_rfc3339(),
            oracle: None,
        });

        let rel = rel_path(DatasetBucket::Dismissed, id);

        if !write_json_immutable(self.root(), &rel, &dismissed)? {
            return Err(LearningError::Conflict("already reviewed".into()));
        }

        Ok(dismissed)
    }

    fn ensure_fresh(&self, example: &DatasetExample) -> Result<(), LearningError> {
        if example.extraction_version != EXTRACTION_VERSION {
            return Err(LearningError::Conflict(
                "candidate was extracted with an obsolete schema; re-extract and review".into(),
            ));
        }

        let events = self.events.read_events()?;
        let revisions = interaction_revisions(&events);

        if revisions.get(&example.source_interaction_id) != Some(&example.source_revision) {
            return Err(LearningError::Conflict(
                "candidate is stale; extract the latest feedback revision before promotion".into(),
            ));
        }

        Ok(())
    }

    fn ensure_unreserved(
        &self,
        example: &DatasetExample,
        split: DatasetBucket,
    ) -> Result<(), LearningError> {
        let other_split = if split == DatasetBucket::Eval {
            DatasetBucket::Training
        } else {
            DatasetBucket::Eval
        };
        let files = example_files(example);

        if self.list(other_split)?.iter().any(|row| {
            row.source_interaction_id == example.source_interaction_id
                || same_task_family(&row.query, &example_files(row), &example.query, &files)
        }) {
            return Err(LearningError::Conflict(
                "query or semantic duplicate reserved for opposite split".into(),
            ));
        }

        if self.list(split)?.iter().any(|row| row.id == example.id) {
            return Err(LearningError::Conflict("already promoted".into()));
        }

        if self
            .list(DatasetBucket::Dismissed)?
            .iter()
            .any(|row| row.id == example.id)
        {
            return Err(LearningError::Conflict("already dismissed".into()));
        }

        Ok(())
    }

    fn lock_promotions(&self) -> Result<std::sync::MutexGuard<'_, ()>, LearningError> {
        self.promotion_lock
            .lock()
            .map_err(|_| LearningError::Storage("dataset promotion lock poisoned".into()))
    }
}

/// Checks if a `DatasetKind` is enabled in the settings toggle map.
pub fn kind_enabled(kind: DatasetKind, flags: &BTreeMap<String, bool>) -> bool {
    flags.get(kind.as_str()).copied().unwrap_or(true)
}
