//! Argument types, JSON schemas, and validation helpers for subagent tools.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::tools::core::ToolOutcome;

use super::config::SubagentError;
use super::roles::SubagentRole;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BriefInput {
    pub(crate) description: String,
    pub(crate) prompt: String,
    pub(crate) agent_type: Option<SubagentRole>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunSubagentsArgs {
    pub(crate) tasks: Vec<BriefInput>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MessageSubagentArgs {
    pub(crate) agent_id: String,
    pub(crate) message: String,
}

pub(crate) fn brief_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["description", "prompt"],
        "properties": {
            "description": { "type": "string", "minLength": 1, "maxLength": 80 },
            "prompt": { "type": "string", "minLength": 1, "maxLength": 16000 },
            "agent_type": { "type": "string" }
        }
    })
}

pub(crate) fn validate_tasks(tasks: &[BriefInput], max_tasks: usize) -> Result<(), SubagentError> {
    if tasks.is_empty() || tasks.len() > max_tasks {
        return Err(SubagentError::InvalidInput(format!(
            "tasks must contain 1–{max_tasks} entries"
        )));
    }

    for brief in tasks {
        validate_brief(brief)?;
    }

    Ok(())
}

pub(crate) fn validate_brief(brief: &BriefInput) -> Result<(), SubagentError> {
    if brief.description.trim().is_empty() || brief.description.chars().count() > 80 {
        return Err(SubagentError::InvalidInput(
            "description must contain 1–80 characters".to_owned(),
        ));
    }

    if brief.prompt.trim().is_empty() || brief.prompt.chars().count() > 16_000 {
        return Err(SubagentError::InvalidInput(
            "prompt must contain 1–16000 characters".to_owned(),
        ));
    }

    Ok(())
}

pub(crate) fn error_outcome(err: SubagentError) -> ToolOutcome {
    ToolOutcome::error(err.code(), err.to_string())
}
