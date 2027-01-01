//! `ToolExecutor` wrappers for `browser_task`, `browser_sessions`, and `browser_close`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::protocol::BrowserTaskOptions;
use super::sessions::BrowserSupervisor;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

/// Builds all three Browser Use tools bound to `supervisor`.
pub fn browser_tools(supervisor: Arc<BrowserSupervisor>) -> Vec<Arc<dyn ToolExecutor>> {
    vec![
        Arc::new(BrowserTaskTool {
            supervisor: Arc::clone(&supervisor),
        }),
        Arc::new(BrowserSessionsTool {
            supervisor: Arc::clone(&supervisor),
        }),
        Arc::new(BrowserCloseTool { supervisor }),
    ]
}

/// Delegates a self-contained browser automation task to the Browser Use worker.
pub struct BrowserTaskTool {
    supervisor: Arc<BrowserSupervisor>,
}

#[async_trait]
impl ToolExecutor for BrowserTaskTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "browser_task".to_string(),
            description: "Delegate a self-contained task to a separate Browser Use agent \
                controlling a local browser. New browsers require a vision-enabled model."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "task": { "type": "string", "minLength": 1, "maxLength": 20000 },
                    "session_id": { "type": "string", "minLength": 1, "maxLength": 100 },
                    "keep_open": { "type": "boolean" }
                },
                "required": ["task"]
            }),
            read_only: false,
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(task) = args.get("task").and_then(Value::as_str) else {
            return ToolOutcome::error(
                "browser_invalid_input",
                "browser_task requires a string 'task' field.",
            );
        };

        let options = BrowserTaskOptions {
            session_id: args
                .get("session_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            keep_open: args.get("keep_open").and_then(Value::as_bool),
        };

        let (project_id, chat_id) = scope_ids(&self.supervisor, ctx);

        match self
            .supervisor
            .run_task(project_id, chat_id, task, options, ctx.cancel.clone())
            .await
        {
            Ok(output) => match serde_json::to_value(output) {
                Ok(value) => ToolOutcome::ok(value),
                Err(err) => ToolOutcome::error("browser_serialization_error", err.to_string()),
            },
            Err(err) => ToolOutcome::error(err.code(), err.to_string()),
        }
    }
}

/// Lists retained browser sessions owned by the current `(project_id, chat_id)`.
pub struct BrowserSessionsTool {
    supervisor: Arc<BrowserSupervisor>,
}

#[async_trait]
impl ToolExecutor for BrowserSessionsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "browser_sessions".to_string(),
            description:
                "List browsers explicitly kept open in this chat, with session_id and busy state."
                    .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, _args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let (project_id, chat_id) = scope_ids(&self.supervisor, ctx);
        let sessions = self.supervisor.list_sessions(project_id, chat_id).await;

        ToolOutcome::ok(json!({ "sessions": sessions }))
    }
}

/// Closes a retained browser session and deletes its temporary profile directory.
pub struct BrowserCloseTool {
    supervisor: Arc<BrowserSupervisor>,
}

#[async_trait]
impl ToolExecutor for BrowserCloseTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "browser_close".to_string(),
            description: "Close a retained browser session from this chat and delete its temporary profile and files."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "session_id": { "type": "string", "minLength": 1, "maxLength": 100 }
                },
                "required": ["session_id"]
            }),
            read_only: false,
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(session_id) = args.get("session_id").and_then(Value::as_str) else {
            return ToolOutcome::error(
                "browser_invalid_input",
                "browser_close requires a string 'session_id' field.",
            );
        };

        let (project_id, chat_id) = scope_ids(&self.supervisor, ctx);

        match self
            .supervisor
            .close_session(project_id, chat_id, session_id)
            .await
        {
            Ok(()) => ToolOutcome::ok(json!({ "status": "closed", "session_id": session_id })),
            Err(err) => ToolOutcome::error(err.code(), err.to_string()),
        }
    }
}

fn scope_ids<'a>(
    supervisor: &'a BrowserSupervisor,
    ctx: &'a ToolCallContext,
) -> (&'a str, &'a str) {
    let project_id = ctx
        .project_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| supervisor.default_project_id());
    let chat_id = ctx
        .chat_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| supervisor.default_chat_id());

    (project_id, chat_id)
}
