//! Task input validation and saved tool-settings permission checks for Browser Use.

use serde_json::Value;

use super::config::BrowserConfig;
use super::error::BrowserError;
use super::protocol::BrowserTaskOptions;

const MAX_TASK_CHARS: usize = 20_000;
const MAX_SESSION_ID_CHARS: usize = 100;

pub(super) fn validate_task_input(
    task: &str,
    options: &BrowserTaskOptions,
) -> Result<(), BrowserError> {
    let trimmed = task.trim();

    if trimmed.is_empty() || task.chars().count() > MAX_TASK_CHARS {
        return Err(BrowserError::InvalidInput(
            "Browser task must contain 1-20000 characters.".to_string(),
        ));
    }

    if let Some(id) = options.session_id.as_deref() {
        if id.is_empty() || id.chars().count() > MAX_SESSION_ID_CHARS {
            return Err(BrowserError::InvalidInput(
                "Invalid browser session_id.".to_string(),
            ));
        }
    }

    Ok(())
}

pub(super) async fn require_permission(
    config: &BrowserConfig,
    disabled: bool,
) -> Result<bool, BrowserError> {
    if disabled || !config.enabled {
        return Err(BrowserError::Disabled);
    }

    let Some(path) = config.settings_path.as_deref() else {
        return Ok(config.vision);
    };

    let saved = match tokio::fs::read_to_string(path).await {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(config.vision),
        Err(err) => return Err(BrowserError::InvalidSettings(err.to_string())),
    };

    let value: Value = serde_json::from_str(&saved)
        .map_err(|err| BrowserError::InvalidSettings(err.to_string()))?;

    if !value.get("webSearch").is_some_and(Value::is_boolean) {
        return Err(BrowserError::InvalidSettings(
            "webSearch must be boolean".to_string(),
        ));
    }

    let browser_use = match value.get("browserUse") {
        None => config.enabled,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            return Err(BrowserError::InvalidSettings(
                "browserUse must be boolean".to_string(),
            ))
        }
    };

    if !browser_use {
        return Err(BrowserError::DisabledInSettings);
    }

    match value.get("browserVision") {
        None => Ok(config.vision),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(BrowserError::InvalidSettings(
            "browserVision must be boolean".to_string(),
        )),
    }
}
