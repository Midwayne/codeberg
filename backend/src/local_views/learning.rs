//! Read-only Knowledge and Learning views.
//!
//! Knowledge (accumulated codebase findings, codebase study notes, dreaming proposals)
//! and Learning (reviewed datasets, feedback, evaluations, and post-training exports)
//! share storage under a project's learning directory but remain strictly distinct concepts.

mod dreaming;
mod evaluations;
mod events;
mod export;
mod export_dedup;
mod export_records;
mod knowledge;
mod review;
mod status;

use super::io::{open_dir_nofollow, read_bounded_in, DEFAULT_JSON_LIMIT};
use super::{LocalViewError, LocalViewResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

pub use dreaming::{read_dreaming_dashboard, read_dreaming_report};
pub use evaluations::{
    read_conversation_feedback, read_evaluation_report, read_evaluations_dashboard,
};
pub use export::{export_dataset, export_dataset_jsonl, export_knowledge_with_repos, EXPORT_TYPES};
pub use knowledge::{
    read_codebase_study_status, read_knowledge_findings, read_knowledge_findings_with_repos,
    KnowledgeArtifact, KnowledgeFindingsView,
};
pub use review::{
    read_review_candidate, read_review_dashboard, ReviewCandidate, ReviewDashboard, ReviewStats,
};
pub use status::{read_learning_status, read_learning_status_with_worker};

pub const KNOWLEDGE_CATEGORIES: [&str; 5] =
    ["services", "flows", "concepts", "debugging", "procedures"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnowledgeCategoriesSettings {
    pub services: bool,
    pub flows: bool,
    pub concepts: bool,
    pub debugging: bool,
    pub procedures: bool,
}

impl Default for KnowledgeCategoriesSettings {
    fn default() -> Self {
        Self {
            services: true,
            flows: true,
            concepts: true,
            debugging: true,
            procedures: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DatasetKindsSettings {
    pub retrieval: bool,
    pub sft: bool,
    pub preferences: bool,
    pub rlvr: bool,
    pub hard_negatives: bool,
    pub hard_negative_candidates: bool,
}

impl Default for DatasetKindsSettings {
    fn default() -> Self {
        Self {
            retrieval: true,
            sft: true,
            preferences: true,
            rlvr: true,
            hard_negatives: true,
            hard_negative_candidates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LearningSettings {
    pub enabled: bool,
    pub history: bool,
    pub history_capture: bool,
    pub history_recall: bool,
    pub knowledge: bool,
    pub knowledge_capture: bool,
    pub knowledge_recall: bool,
    pub knowledge_refresh: bool,
    pub dreaming: bool,
    pub profile: bool,
    pub portable: bool,
    pub portable_notes: bool,
    pub codebase_learnings: bool,
    pub datasets: bool,
    pub training: bool,
    pub evals: bool,
    pub categories: KnowledgeCategoriesSettings,
    pub kinds: DatasetKindsSettings,
}

impl Default for LearningSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            history: true,
            history_capture: true,
            history_recall: true,
            knowledge: true,
            knowledge_capture: true,
            knowledge_recall: true,
            knowledge_refresh: true,
            dreaming: false,
            profile: true,
            portable: false,
            portable_notes: false,
            codebase_learnings: false,
            datasets: true,
            training: true,
            evals: true,
            categories: KnowledgeCategoriesSettings::default(),
            kinds: DatasetKindsSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearningSettingsView {
    pub settings: LearningSettings,
    pub recovered_from_corrupt: bool,
}

/// Read `<learning_root>/settings.json`, pausing safely (`enabled = false`) if corrupt.
pub fn read_learning_settings(learning_root: &Path) -> LocalViewResult<LearningSettingsView> {
    let dir = match open_dir_nofollow(learning_root) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(default_settings_view());
        }
        Err(error) => {
            return Err(LocalViewError::unavailable(format!(
                "Cannot read learning directory: {error}"
            )));
        }
    };

    let bytes = match read_bounded_in(&dir, "settings.json", DEFAULT_JSON_LIMIT) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(default_settings_view()),
        Err(error) => {
            return Err(LocalViewError::unavailable(format!(
                "Cannot read learning settings: {error}"
            )));
        }
    };

    let defaults_json = serde_json::to_value(LearningSettings::default())
        .map_err(|error| LocalViewError::unavailable(error.to_string()))?;

    let Some(Value::Object(raw_map)) = serde_json::from_slice::<Value>(&bytes).ok() else {
        return Ok(paused_from_corrupt());
    };

    if has_wrong_type(&defaults_json, &raw_map) {
        return Ok(paused_from_corrupt());
    }

    let merged = merge_known(&defaults_json, &raw_map);
    let settings = serde_json::from_value::<LearningSettings>(merged)
        .unwrap_or_else(|_| paused_from_corrupt().settings);

    Ok(LearningSettingsView {
        settings,
        recovered_from_corrupt: false,
    })
}

fn default_settings_view() -> LearningSettingsView {
    LearningSettingsView {
        settings: LearningSettings::default(),
        recovered_from_corrupt: false,
    }
}

fn paused_from_corrupt() -> LearningSettingsView {
    LearningSettingsView {
        settings: LearningSettings {
            enabled: false,
            ..LearningSettings::default()
        },
        recovered_from_corrupt: true,
    }
}

fn has_wrong_type(base: &Value, raw: &Map<String, Value>) -> bool {
    let Some(base_map) = base.as_object() else {
        return false;
    };

    base_map.iter().any(|(key, expected)| {
        let Some(saved) = raw.get(key) else {
            return false;
        };

        if expected.is_boolean() {
            !saved.is_boolean()
        } else if expected.is_object() {
            !saved
                .as_object()
                .is_some_and(|nested| !has_wrong_type(expected, nested))
        } else {
            false
        }
    })
}

fn merge_known(base: &Value, raw: &Map<String, Value>) -> Value {
    let Some(base_map) = base.as_object() else {
        return base.clone();
    };

    let mut out = base_map.clone();
    for (key, expected) in base_map {
        let Some(saved) = raw.get(key) else {
            continue;
        };

        if expected.is_boolean() && saved.is_boolean() {
            out.insert(key.clone(), saved.clone());
        } else if expected.is_object() {
            if let Some(nested) = saved.as_object() {
                out.insert(key.clone(), merge_known(expected, nested));
            }
        }
    }

    Value::Object(out)
}
