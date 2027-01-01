//! Fixed-point dreaming projection, `in_effect` tracking, and dashboard summaries.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::knowledge::types::{artifact_fingerprint, KnowledgeArtifact, KnowledgeStatus};

pub use crate::knowledge::dreaming_types::{
    DreamingChange, DreamingDecision, DreamingDecisionEntry, DreamingInputRef, DreamingReceipt,
    DreamingReport, DreamingStatus,
};

/// Projects applied dreaming reports onto current artifacts and reports which remain `in_effect`.
pub fn project_dreaming(
    artifacts: &[KnowledgeArtifact],
    reports: &[DreamingReport],
    fresh_ids: &BTreeSet<String>,
) -> (Vec<KnowledgeArtifact>, BTreeSet<String>) {
    let mut available = fresh_ids.clone();
    let mut current: HashMap<String, KnowledgeArtifact> = artifacts
        .iter()
        .map(|artifact| (artifact.id.clone(), artifact.clone()))
        .collect();

    let mut applied: Vec<&DreamingReport> = reports
        .iter()
        .filter(|report| report.status == DreamingStatus::Applied)
        .collect();

    applied.sort_by(|left, right| {
        let a = left
            .decisions
            .first()
            .map(|entry| entry.timestamp.as_str())
            .unwrap_or("");
        let b = right
            .decisions
            .first()
            .map(|entry| entry.timestamp.as_str())
            .unwrap_or("");
        a.cmp(b).then_with(|| left.id.cmp(&right.id))
    });

    let mut remaining: BTreeSet<String> = applied.iter().map(|r| r.id.clone()).collect();

    loop {
        let mut progressed = false;

        for report in &applied {
            if !remaining.contains(&report.id) {
                continue;
            }

            let all_match = report.changes.iter().all(|change| {
                current.get(&change.before.id).is_some_and(|artifact| {
                    available.contains(&change.before.id)
                        && artifact_fingerprint(artifact) == artifact_fingerprint(&change.before)
                })
            });

            if !all_match {
                continue;
            }

            for change in &report.changes {
                if change.after.status == KnowledgeStatus::Archived {
                    available.remove(&change.after.id);
                }

                current.insert(change.after.id.clone(), change.after.clone());
            }

            remaining.remove(&report.id);
            progressed = true;
        }

        if !progressed {
            break;
        }
    }

    let in_effect: BTreeSet<String> = applied
        .into_iter()
        .filter(|report| !remaining.contains(&report.id))
        .map(|report| report.id.clone())
        .collect();

    (current.into_values().collect(), in_effect)
}

/// Converts a full report into the summary shape emitted by `GET /api/learning/dreaming`.
pub fn summarize_report(report: &DreamingReport, in_effect: &BTreeSet<String>) -> Value {
    let changes: Vec<Value> = report
        .changes
        .iter()
        .map(|change| {
            json!({
                "id": change.after.id,
                "title": change.after.title,
                "status": change.after.status.as_str(),
                "reason": change.reason,
            })
        })
        .collect();

    let mut out = serde_json::to_value(report).unwrap_or_else(|_| json!({}));

    if let Some(obj) = out.as_object_mut() {
        obj.insert("changes".to_owned(), Value::Array(changes));

        if report.status == DreamingStatus::Applied {
            obj.insert(
                "in_effect".to_owned(),
                Value::Bool(in_effect.contains(&report.id)),
            );
        }
    }

    out
}

/// Infers report status when one or more newer receipt files exist on disk but are unreadable.
pub fn infer_receipt_status(status: DreamingStatus, unreadable: usize) -> DreamingStatus {
    if unreadable == 0 {
        return status;
    }

    match status {
        DreamingStatus::Applied => DreamingStatus::Undone,
        DreamingStatus::Proposed => DreamingStatus::Dismissed,
        DreamingStatus::Undone => DreamingStatus::Undone,
        DreamingStatus::Dismissed => DreamingStatus::Dismissed,
    }
}
