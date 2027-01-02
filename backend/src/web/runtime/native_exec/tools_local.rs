//! Native `ToolExecutor` wrappers for context and worklist tools.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_agent::context::{
    context_tool_specs, grep_context, read_context, tail_context, ContextStore, GrepInput,
    ReadInput, TailInput,
};
use codeberg_agent::worklist::{
    handle_worklist_add, handle_worklist_read, handle_worklist_retire, worklist_tool_specs,
    NewEntry, ReadInput as WorklistReadInput, RetireInput, WorklistStore,
};
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use serde_json::{json, Value};

/// Registers `context_read`, `context_grep`, and `context_tail` over `store`.
pub(crate) fn register_context_tools(registry: &mut ToolRegistry, store: Arc<ContextStore>) {
    for spec in context_tool_specs() {
        registry.register(Arc::new(ContextTool {
            name: spec.name,
            description: spec.description,
            input_schema: spec.input_schema,
            store: Arc::clone(&store),
        }));
    }
}

struct ContextTool {
    name: &'static str,
    description: &'static str,
    input_schema: Value,
    store: Arc<ContextStore>,
}

#[async_trait]
impl ToolExecutor for ContextTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: self.description.to_owned(),
            input_schema: self.input_schema.clone(),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let store = Arc::clone(&self.store);
        let name = self.name;

        let output = tokio::task::spawn_blocking(move || match name {
            "context_grep" => match serde_json::from_value::<GrepInput>(args) {
                Ok(input) => Ok(grep_context(&store, &input)),
                Err(err) => Err(format!("invalid context_grep arguments: {err}")),
            },
            "context_tail" => match serde_json::from_value::<TailInput>(args) {
                Ok(input) => Ok(tail_context(&store, &input.path, input.lines)),
                Err(err) => Err(format!("invalid context_tail arguments: {err}")),
            },
            "context_read" => match serde_json::from_value::<ReadInput>(args) {
                Ok(input) => Ok(read_context(
                    &store,
                    &input.path,
                    input.start_line,
                    input.end_line,
                    input.start_column,
                )),
                Err(err) => Err(format!("invalid context_read arguments: {err}")),
            },
            _ => Err(format!("unknown context tool: {name}")),
        })
        .await;

        match output {
            Ok(Ok(text)) => ToolOutcome::ok(json!({ "text": text })),
            Ok(Err(message)) => ToolOutcome::error("invalid_context_input", message),
            Err(err) => ToolOutcome::error("context_task_failed", err.to_string()),
        }
    }
}

/// Registers `worklist_add`, `worklist_read`, and `worklist_retire` over `store`.
pub(crate) fn register_worklist_tools(registry: &mut ToolRegistry, store: Arc<WorklistStore>) {
    for spec in worklist_tool_specs() {
        registry.register(Arc::new(WorklistTool {
            name: spec.name,
            description: spec.description,
            input_schema: spec.input_schema,
            store: Arc::clone(&store),
        }));
    }
}

struct WorklistTool {
    name: &'static str,
    description: String,
    input_schema: Value,
    store: Arc<WorklistStore>,
}

#[async_trait]
impl ToolExecutor for WorklistTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: self.description.clone(),
            input_schema: self.input_schema.clone(),
            read_only: self.name == "worklist_read",
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let actor = ctx.run_id.as_deref();

        match self.name {
            "worklist_add" => {
                let items: Vec<NewEntry> = match args
                    .get("items")
                    .cloned()
                    .ok_or_else(|| "missing items array".to_owned())
                    .and_then(|val| serde_json::from_value(val).map_err(|err| err.to_string()))
                {
                    Ok(items) => items,
                    Err(msg) => return ToolOutcome::error("invalid_worklist_input", msg),
                };

                match handle_worklist_add(&self.store, &items, actor).await {
                    Ok(res) => ToolOutcome::ok(serde_json::to_value(res).unwrap_or(Value::Null)),
                    Err(err) => ToolOutcome::error(err.code(), err.to_string()),
                }
            }
            "worklist_read" => {
                let input: WorklistReadInput = match serde_json::from_value(args) {
                    Ok(input) => input,
                    Err(err) => {
                        return ToolOutcome::error("invalid_worklist_input", err.to_string());
                    }
                };

                match handle_worklist_read(&self.store, &input).await {
                    Ok(res) => ToolOutcome::ok(serde_json::to_value(res).unwrap_or(Value::Null)),
                    Err(err) => ToolOutcome::error(err.code(), err.to_string()),
                }
            }
            "worklist_retire" => {
                let input: RetireInput = match serde_json::from_value(args) {
                    Ok(input) => input,
                    Err(err) => {
                        return ToolOutcome::error("invalid_worklist_input", err.to_string());
                    }
                };

                match handle_worklist_retire(&self.store, &input, actor).await {
                    Ok(res) => ToolOutcome::ok(serde_json::to_value(res).unwrap_or(Value::Null)),
                    Err(err) => ToolOutcome::error(err.code(), err.to_string()),
                }
            }
            other => ToolOutcome::error("unknown_tool", format!("Unknown worklist tool: {other}")),
        }
    }
}
