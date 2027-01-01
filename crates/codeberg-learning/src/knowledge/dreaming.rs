//! Dreaming consolidation report store (`dreaming/dream-*.json`) with immutable receipts.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::Value;

use crate::error::LearningError;
use crate::io::{read_bytes_optional, resolve_contained_path};
use crate::knowledge::artifact_io::write_text_atomic;
use crate::knowledge::dreaming_io::{read_latest_receipt, write_json_immutable};
use crate::knowledge::dreaming_ops::{
    build_dashboard, compute_in_effect, enqueue_dreaming_job, ensure_report_current,
    next_decision_status,
};
use crate::knowledge::dreaming_projection::{
    DreamingDecision, DreamingDecisionEntry, DreamingReceipt, DreamingReport, DreamingStatus,
};
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::types::RepositoryVersion;
use crate::settings::LearningSettings;

/// Manages immutable dreaming proposals, decision receipts, and live `in_effect` projections.
#[derive(Debug, Clone)]
pub struct DreamingStore {
    root: PathBuf,
}

impl DreamingStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Validates a dreaming report ID (`dream-[a-z0-9-]{1,70}`).
    pub fn validate_id(id: &str) -> Result<(), LearningError> {
        let Some(rest) = id.strip_prefix("dream-") else {
            return Err(LearningError::InvalidInput(
                "invalid dreaming report id".into(),
            ));
        };

        let valid = (1..=70).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');

        if valid {
            Ok(())
        } else {
            Err(LearningError::InvalidInput(
                "invalid dreaming report id".into(),
            ))
        }
    }

    /// Saves a new dreaming proposal immutably at `dreaming/<id>.json`.
    pub fn save(&self, report: &DreamingReport) -> Result<DreamingReport, LearningError> {
        Self::validate_id(&report.id)?;
        let rel = PathBuf::from("dreaming").join(format!("{}.json", report.id));
        write_json_immutable(&self.root, &rel, report)?;

        self.get(&report.id)?
            .ok_or_else(|| LearningError::Storage("saved dreaming report could not be read".into()))
    }

    /// Reads one dreaming report merged with its latest readable decision receipt.
    pub fn get(&self, id: &str) -> Result<Option<DreamingReport>, LearningError> {
        Self::validate_id(id)?;
        let rel = PathBuf::from("dreaming").join(format!("{id}.json"));

        let Some(bytes) = read_bytes_optional(&self.root, &rel)? else {
            return Ok(None);
        };

        let Ok(mut report) = serde_json::from_slice::<DreamingReport>(&bytes) else {
            return Ok(None);
        };

        let receipt = read_latest_receipt(&self.root, id, &report)?;
        report.status = receipt.status;
        report.decisions = receipt.decisions;

        Ok(Some(report))
    }

    /// Lists valid dreaming reports ordered newest first.
    pub fn list(&self) -> Result<Vec<DreamingReport>, LearningError> {
        let rel = PathBuf::from("dreaming");
        let dir = resolve_contained_path(&self.root, &rel)?;

        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(LearningError::Storage(err.to_string())),
        };

        let mut reports = Vec::new();

        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };

            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };

            if Self::validate_id(id).is_err() {
                continue;
            }

            if let Ok(Some(report)) = self.get(id) {
                reports.push(report);
            }
        }

        reports.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| right.id.cmp(&left.id))
        });

        Ok(reports)
    }

    /// Applies, undoes, or dismisses a dreaming report using immutable numbered receipts.
    pub async fn decide(
        &self,
        id: &str,
        action: DreamingDecision,
        store: &KnowledgeStore,
        repos: &[RepositoryVersion],
        settings: &LearningSettings,
    ) -> Result<DreamingReport, LearningError> {
        if !settings.enabled || !settings.knowledge {
            return Err(LearningError::Conflict("Daily reports are paused.".into()));
        }

        let Some(mut report) = self.get(id)? else {
            return Err(LearningError::NotFound("dreaming report not found".into()));
        };

        let next_status = next_decision_status(&report, action, settings)?;

        if action == DreamingDecision::Apply {
            ensure_report_current(self, &report, store, repos).await?;
        }

        let mut decisions = report.decisions.clone();
        decisions.push(DreamingDecisionEntry {
            action,
            timestamp: Utc::now().to_rfc3339(),
        });

        let receipt = DreamingReceipt {
            status: next_status,
            decisions: decisions.clone(),
        };
        let receipt_rel = PathBuf::from("dreaming")
            .join(id)
            .join(format!("{:08}.json", decisions.len()));

        if !write_json_immutable(&self.root, &receipt_rel, &receipt)? {
            return Err(LearningError::Conflict(
                "dreaming decision already changed; refresh the report".into(),
            ));
        }

        let _ = write_text_atomic(
            &self.root,
            Path::new("dreaming/.revision"),
            &format!("{}\n", Utc::now().timestamp_millis()),
        );

        report.status = next_status;
        report.decisions = decisions;
        report.in_effect = (next_status == DreamingStatus::Applied).then_some(true);

        Ok(report)
    }

    /// Computes which applied reports remain `in_effect` against current fresh artifacts.
    pub async fn in_effect(
        &self,
        store: &KnowledgeStore,
        repos: &[RepositoryVersion],
    ) -> Result<BTreeSet<String>, LearningError> {
        compute_in_effect(self, store, repos).await
    }

    /// Queues a `consolidate_knowledge` job record under `jobs/pending/` matching `local_views`.
    pub fn enqueue_request(&self, settings: &LearningSettings) -> Result<Value, LearningError> {
        enqueue_dreaming_job(&self.root, settings)
    }

    /// Builds the dreaming dashboard JSON matching `backend/src/local_views/learning/dreaming.rs`.
    pub async fn dashboard(
        &self,
        store: &KnowledgeStore,
        repos: &[RepositoryVersion],
        settings: &LearningSettings,
    ) -> Result<Value, LearningError> {
        build_dashboard(&self.root, self, store, repos, settings).await
    }
}
