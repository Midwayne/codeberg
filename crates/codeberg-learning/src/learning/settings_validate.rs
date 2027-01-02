//! Strict settings patch validation rejecting unknown keys and non-boolean values.

use serde_json::{Map, Value};

use crate::error::LearningError;
use crate::settings::LearningSettings;

/// Rejects unknown keys and non-boolean leaf values matching `preferences.ts`.
pub fn validate_settings_patch(
    current: &LearningSettings,
    patch: &Value,
) -> Result<(), LearningError> {
    let base =
        serde_json::to_value(current).map_err(|err| LearningError::Storage(err.to_string()))?;
    let Some(base_map) = base.as_object() else {
        return Ok(());
    };

    validate_object(base_map, patch)
}

fn validate_object(base: &Map<String, Value>, patch: &Value) -> Result<(), LearningError> {
    let Some(patch_map) = patch.as_object() else {
        return Err(LearningError::InvalidInput(
            "settings must be an object".into(),
        ));
    };

    for (key, value) in patch_map {
        let Some(expected) = base.get(key) else {
            return Err(LearningError::InvalidInput(format!(
                "unknown learning setting: {key}"
            )));
        };

        if let Some(nested_base) = expected.as_object() {
            validate_object(nested_base, value)?;
        } else if !value.is_boolean() {
            return Err(LearningError::InvalidInput(format!(
                "{key} must be a boolean"
            )));
        }
    }

    Ok(())
}
