//! `ToolExecutor` implementations for `run_subagents`, `run_subagent`, and `message_subagent`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

use super::names::{MESSAGE_SUBAGENT_TOOL, RUN_SUBAGENTS_TOOL, RUN_SUBAGENT_TOOL};
use super::runner::{run_turns_with_progress, SubagentRuntime, SubagentTurn};
use super::tool_schemas::{
    brief_schema, error_outcome, validate_brief, validate_tasks, BriefInput, MessageSubagentArgs,
    RunSubagentsArgs,
};
use super::transcript::{restore_session, unknown_subagent_error};

/// Parallel subagent fan-out tool (`run_subagents`).
pub struct RunSubagentsTool {
    runtime: Arc<SubagentRuntime>,
}

impl RunSubagentsTool {
    /// Creates a `run_subagents` executor backed by `runtime`.
    pub fn new(runtime: Arc<SubagentRuntime>) -> Self {
        Self { runtime }
    }
}

#[async_trait]
impl ToolExecutor for RunSubagentsTool {
    fn spec(&self) -> ToolSpec {
        let max_tasks = self.runtime.config.max_subagents;
        let role_names = self.runtime.role_catalog.names();

        ToolSpec {
            name: RUN_SUBAGENTS_TOOL.to_owned(),
            title: Some("Run subagents".to_owned()),
            description: format!(
                "Run up to {max_tasks} independent tasks in parallel, each on a fresh subagent. \
                 Returns one report per task, in order, with an agent_id for message_subagent."
            ),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["tasks"],
                "properties": {
                    "tasks": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": max_tasks,
                        "items": brief_schema(&role_names),
                    }
                }
            }),
            read_only: false,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let parsed: RunSubagentsArgs = match serde_json::from_value(args) {
            Ok(val) => val,
            Err(err) => {
                return ToolOutcome::error(
                    "invalid_subagent_input",
                    format!("Invalid run_subagents arguments: {err}"),
                );
            }
        };

        if let Err(err) = validate_tasks(
            &parsed.tasks,
            self.runtime.config.max_subagents,
            &self.runtime.role_catalog,
        ) {
            return error_outcome(err);
        }

        let scope = self.runtime.scopes.for_chat(ctx.chat_id.as_deref());
        let depth = self.runtime.current_depth + 1;
        let turns = parsed
            .tasks
            .into_iter()
            .map(|brief| SubagentTurn {
                session: scope.store.create(
                    brief.agent_type.unwrap_or_default(),
                    brief.description,
                    depth,
                ),
                input: brief.prompt,
            })
            .collect();

        match run_turns_with_progress(Arc::clone(&self.runtime), scope.store, turns, ctx).await {
            Ok(results) => ToolOutcome::ok(json!({ "results": results })),
            Err(err) => error_outcome(err),
        }
    }
}

/// Single-subagent delegation tool (`run_subagent`), retained for direct programmatic use.
pub struct RunSubagentTool {
    runtime: Arc<SubagentRuntime>,
}

impl RunSubagentTool {
    /// Creates a `run_subagent` executor backed by `runtime`.
    pub fn new(runtime: Arc<SubagentRuntime>) -> Self {
        Self { runtime }
    }
}

#[async_trait]
impl ToolExecutor for RunSubagentTool {
    fn spec(&self) -> ToolSpec {
        let role_names = self.runtime.role_catalog.names();

        ToolSpec {
            name: RUN_SUBAGENT_TOOL.to_owned(),
            title: Some("Run subagent".to_owned()),
            description: "Run one self-contained task on a fresh subagent and return its report."
                .to_owned(),
            input_schema: brief_schema(&role_names),
            read_only: false,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let brief: BriefInput = match serde_json::from_value(args) {
            Ok(val) => val,
            Err(err) => {
                return ToolOutcome::error(
                    "invalid_subagent_input",
                    format!("Invalid run_subagent arguments: {err}"),
                );
            }
        };

        if let Err(err) = validate_brief(&brief, &self.runtime.role_catalog) {
            return error_outcome(err);
        }

        let scope = self.runtime.scopes.for_chat(ctx.chat_id.as_deref());
        let depth = self.runtime.current_depth + 1;
        let session = scope.store.create(
            brief.agent_type.unwrap_or_default(),
            brief.description,
            depth,
        );
        let turns = vec![SubagentTurn {
            session,
            input: brief.prompt,
        }];

        match run_turns_with_progress(Arc::clone(&self.runtime), scope.store, turns, ctx).await {
            Ok(mut results) => match results.pop() {
                Some(report) => {
                    ToolOutcome::ok(serde_json::to_value(report).unwrap_or(Value::Null))
                }
                None => ToolOutcome::error("subagent_driver_error", "Subagent produced no report."),
            },
            Err(err) => error_outcome(err),
        }
    }
}

/// Follow-up tool continuing an existing or transcript-restored subagent (`message_subagent`).
pub struct MessageSubagentTool {
    runtime: Arc<SubagentRuntime>,
}

impl MessageSubagentTool {
    /// Creates a `message_subagent` executor backed by `runtime`.
    pub fn new(runtime: Arc<SubagentRuntime>) -> Self {
        Self { runtime }
    }
}

#[async_trait]
impl ToolExecutor for MessageSubagentTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: MESSAGE_SUBAGENT_TOOL.to_owned(),
            title: Some("Message subagent".to_owned()),
            description:
                "Send a follow-up to a finished subagent by agent_id. It keeps its own history \
                 and returns a new report."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["agent_id", "message"],
                "properties": {
                    "agent_id": { "type": "string", "minLength": 1 },
                    "message": { "type": "string", "minLength": 1, "maxLength": 16000 }
                }
            }),
            read_only: false,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let parsed: MessageSubagentArgs = match serde_json::from_value(args) {
            Ok(val) => val,
            Err(err) => {
                return ToolOutcome::error(
                    "invalid_subagent_input",
                    format!("Invalid message_subagent arguments: {err}"),
                );
            }
        };

        if parsed.agent_id.trim().is_empty()
            || parsed.message.trim().is_empty()
            || parsed.message.chars().count() > 16_000
        {
            return ToolOutcome::error(
                "invalid_subagent_input",
                "agent_id and message must be non-empty (message max 16000 chars).",
            );
        }

        let scope = self.runtime.scopes.for_chat(ctx.chat_id.as_deref());
        let restored = match scope.store.get(&parsed.agent_id) {
            Some(session) => Some(session),
            None => match &ctx.context_store {
                Some(cs) => restore_session(cs, &parsed.agent_id, ctx.chat_id.as_deref()).await,
                None => None,
            },
        };

        let Some(session) = restored else {
            return error_outcome(unknown_subagent_error(&parsed.agent_id));
        };

        let adopted = scope.store.adopt(session);
        let turns = vec![SubagentTurn {
            session: adopted,
            input: parsed.message,
        }];

        match run_turns_with_progress(Arc::clone(&self.runtime), scope.store, turns, ctx).await {
            Ok(results) => ToolOutcome::ok(json!({ "results": results })),
            Err(err) => error_outcome(err),
        }
    }
}

/// Returns `run_subagents` and `message_subagent` bound to `runtime`.
pub fn subagent_tools(runtime: Arc<SubagentRuntime>) -> Vec<Arc<dyn ToolExecutor>> {
    vec![
        Arc::new(RunSubagentsTool::new(Arc::clone(&runtime))),
        Arc::new(MessageSubagentTool::new(runtime)),
    ]
}
