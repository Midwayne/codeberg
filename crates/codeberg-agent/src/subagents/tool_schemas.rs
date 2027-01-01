//! Argument types, JSON schemas, and validation helpers for subagent tools.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::tools::core::ToolOutcome;

use super::config::SubagentError;
use super::roles::{RoleCatalog, SubagentRole};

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

pub(crate) fn brief_schema(role_names: &[String]) -> Value {
    let agent_type_schema = if role_names.is_empty() {
        json!({ "type": "string" })
    } else {
        json!({ "type": "string", "enum": role_names })
    };

    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["description", "prompt"],
        "properties": {
            "description": { "type": "string", "minLength": 1, "maxLength": 80 },
            "prompt": { "type": "string", "minLength": 1, "maxLength": 16000 },
            "agent_type": agent_type_schema
        }
    })
}

pub(crate) fn validate_tasks(
    tasks: &[BriefInput],
    max_tasks: usize,
    catalog: &RoleCatalog,
) -> Result<(), SubagentError> {
    if tasks.is_empty() || tasks.len() > max_tasks {
        return Err(SubagentError::InvalidInput(format!(
            "tasks must contain 1–{max_tasks} entries"
        )));
    }

    for brief in tasks {
        validate_brief(brief, catalog)?;
    }

    Ok(())
}

pub(crate) fn validate_brief(
    brief: &BriefInput,
    catalog: &RoleCatalog,
) -> Result<(), SubagentError> {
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

    if let Some(role) = &brief.agent_type {
        if catalog.get(role).is_none() {
            let expected = catalog.names().join(", ");

            return Err(SubagentError::InvalidInput(format!(
                "unknown agent_type \"{}\"; expected one of: {expected}",
                role.as_str()
            )));
        }
    }

    Ok(())
}

pub(crate) fn error_outcome(err: SubagentError) -> ToolOutcome {
    ToolOutcome::error(err.code(), err.to_string())
}
