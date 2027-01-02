//! Shared settings schema matching `backend/src/local_views/learning.rs` field-for-field.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::LearningError;
use crate::io::{read_bytes_optional, write_json_atomic};

/// Supported Knowledge artifact category directory names.
pub const KNOWLEDGE_CATEGORIES: [&str; 5] =
    ["services", "flows", "concepts", "debugging", "procedures"];

/// Per-category Knowledge toggles.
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

/// Per-kind Learning dataset toggles.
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

/// Persisted `<learning_root>/settings.json` controlling Knowledge and Learning components.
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

/// Reads `<learning_root>/settings.json`, safely pausing (`enabled = false`) on corrupt files.
pub fn read_settings(learning_root: &Path) -> Result<LearningSettings, LearningError> {
    let Some(bytes) = read_bytes_optional(learning_root, Path::new("settings.json"))? else {
        return Ok(LearningSettings::default());
    };

    let Ok(raw) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(paused_defaults());
    };

    let Some(raw_map) = raw.as_object() else {
        return Ok(paused_defaults());
    };

    let defaults_json = serde_json::to_value(LearningSettings::default())
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    if has_wrong_type(&defaults_json, raw_map) {
        return Ok(paused_defaults());
    }

    let merged = merge_known(&defaults_json, raw_map);
    serde_json::from_value(merged).or_else(|_| Ok(paused_defaults()))
}

/// Atomically writes `<learning_root>/settings.json`.
pub fn write_settings(
    learning_root: &Path,
    settings: &LearningSettings,
) -> Result<(), LearningError> {
    write_json_atomic(learning_root, Path::new("settings.json"), settings)
}

/// Validates and merges a partial JSON settings patch onto `current`.
pub fn apply_settings_patch(
    current: &LearningSettings,
    patch: &Value,
) -> Result<LearningSettings, LearningError> {
    let Some(patch_map) = patch.as_object() else {
        return Err(LearningError::InvalidInput(
            "settings patch must be a JSON object".into(),
        ));
    };

    let base =
        serde_json::to_value(current).map_err(|err| LearningError::Storage(err.to_string()))?;

    if has_wrong_type(&base, patch_map) {
        return Err(LearningError::InvalidInput(
            "settings patch contains invalid field types".into(),
        ));
    }

    let merged = merge_known(&base, patch_map);
    serde_json::from_value(merged).map_err(|err| LearningError::InvalidInput(err.to_string()))
}

fn paused_defaults() -> LearningSettings {
    LearningSettings {
        enabled: false,
        ..LearningSettings::default()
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
