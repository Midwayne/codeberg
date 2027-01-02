//! Per-model execution overrides parsed from `models.yml`.

use std::path::Path;

use serde_json::{Map, Value};

use crate::error::LlmError;
use crate::registry_types::{ModelOverrides, ModelTier};

const MIN_TOOL_OUTPUT_LIMIT: u64 = 4_000;

pub(crate) fn parse_overrides(
    obj: &Map<String, Value>,
    key: &str,
    base_dir: &Path,
) -> Result<Option<ModelOverrides>, LlmError> {
    let mut overrides = ModelOverrides::default();
    let mut present = false;

    if let Some(v) = obj.get("tier") {
        let normalized = v.as_str().map(|s| s.trim().to_ascii_lowercase());

        overrides.tier = Some(match normalized.as_deref() {
            Some("standard") => ModelTier::Standard,
            Some("light") => ModelTier::Light,
            _ => return Err(LlmError::Configuration(format!("invalid tier for {key}"))),
        });
        present = true;
    }

    if let Some(v) = obj.get("tool_batch") {
        overrides.tool_batch = Some(
            v.as_bool()
                .ok_or_else(|| LlmError::Configuration(format!("invalid tool_batch for {key}")))?,
        );
        present = true;
    }

    if let Some(v) = obj.get("tool_output_limit") {
        let limit = v
            .as_u64()
            .filter(|&n| n >= MIN_TOOL_OUTPUT_LIMIT)
            .ok_or_else(|| {
                LlmError::Configuration(format!("invalid tool_output_limit for {key}"))
            })?;
        overrides.tool_output_limit = Some(limit);
        present = true;
    }

    if let Some(v) = obj.get("instructions") {
        let raw_path = v
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| LlmError::Configuration(format!("invalid instructions for {key}")))?;

        let path = Path::new(raw_path);
        overrides.instructions_file = Some(if path.is_absolute() {
            path.to_path_buf()
        } else {
            base_dir.join(path)
        });
        present = true;
    }

    Ok(present.then_some(overrides))
}
