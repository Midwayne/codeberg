//! General read-only `batch` tool running up to 8 independent `ToolRegistry` calls concurrently.

use async_trait::async_trait;
use futures::future::join_all;
use serde_json::{json, Value};

use super::spill::present_value;
use crate::context::SPILL_CHARS;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use crate::tools::script::is_script_builtin_allowed;

/// Canonical name matching `origin/master:agent/src/core/tools/batch.ts`.
pub const BATCH_TOOL: &str = "batch";

/// Maximum independent tool calls executed per `batch` invocation.
pub const MAX_BATCH_TOOL_CALLS: usize = 8;

/// Shared inline spill budget across all results in a single batch.
const BATCH_OUTPUT_CHARS: usize = 2 * SPILL_CHARS;

/// Minimum per-call spill threshold so small previews remain useful.
const MIN_CALL_CHARS: usize = 4_000;

/// Returns `true` when `spec` is a read-only built-in tool eligible for `batch`.
pub fn is_batchable(spec: &ToolSpec) -> bool {
    is_script_builtin_allowed(spec)
}

/// Executes up to 8 independent read-only tool calls concurrently over a `ToolRegistry`.
pub struct BatchTool {
    registry: ToolRegistry,
}

impl BatchTool {
    /// Creates a `batch` executor wrapping all batchable read-only tools in `registry`.
    pub fn new(registry: ToolRegistry) -> Self {
        Self { registry }
    }

    fn batchable_names(&self) -> Vec<String> {
        self.registry
            .specs()
            .into_iter()
            .filter(is_batchable)
            .map(|spec| spec.name)
            .collect()
    }
}

#[async_trait]
impl ToolExecutor for BatchTool {
    fn spec(&self) -> ToolSpec {
        let names = self.batchable_names();
        let mut tool_prop = json!({
            "type": "string",
            "description": "tool name",
        });

        if !names.is_empty() {
            tool_prop["enum"] = json!(names);
        }

        ToolSpec {
            name: BATCH_TOOL.to_owned(),
            title: Some("Batch tool calls".to_owned()),
            description: format!(
                "Run up to {MAX_BATCH_TOOL_CALLS} independent read-only tool calls at once and \
                 get every result in one response. Results come back in call order; one failing \
                 call does not fail the others."
            ),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["calls"],
                "properties": {
                    "calls": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_BATCH_TOOL_CALLS,
                        "items": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["tool", "args"],
                            "properties": {
                                "tool": tool_prop,
                                "args": {
                                    "type": "object",
                                    "additionalProperties": true,
                                    "description": "that tool's arguments, exactly as for a direct call"
                                }
                            }
                        }
                    }
                }
            }),
            read_only: true,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(raw_calls) = args.get("calls").and_then(Value::as_array) else {
            return ToolOutcome::error("invalid_args", "calls must be a non-empty array.");
        };

        if raw_calls.is_empty() {
            return ToolOutcome::error("invalid_args", "calls must contain at least one entry.");
        }

        let count = raw_calls.len().min(MAX_BATCH_TOOL_CALLS);
        let skipped = raw_calls.len().saturating_sub(count);
        let per_call_limit = (BATCH_OUTPUT_CHARS / count.max(1)).max(MIN_CALL_CHARS);

        let futs = raw_calls
            .iter()
            .take(count)
            .enumerate()
            .map(|(index, entry)| run_one(&self.registry, entry, per_call_limit, ctx, index));

        let mut results = join_all(futs).await;

        if skipped > 0 {
            results.push(json!({
                "error": format!(
                    "{skipped} call(s) over the {MAX_BATCH_TOOL_CALLS}-call limit were not run"
                )
            }));
        }

        ToolOutcome::ok(Value::Array(results))
    }
}

async fn run_one(
    registry: &ToolRegistry,
    entry: &Value,
    limit: usize,
    ctx: &ToolCallContext,
    index: usize,
) -> Value {
    let name = entry
        .get("tool")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let Some(executor) = registry
        .get(&name)
        .filter(|tool| is_batchable(&tool.spec()))
    else {
        let display = if name.is_empty() { "(missing)" } else { &name };
        return json!({
            "tool": name,
            "error": format!("unknown or non-batchable tool: {display}"),
        });
    };

    let call_args = match entry.get("args") {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    };

    let mut child_ctx = ctx.clone();
    child_ctx.tool_call_id = format!("{}:{index}", ctx.tool_call_id);

    match executor.execute(call_args.clone(), &child_ctx).await {
        ToolOutcome::Ok { output, .. } => {
            let spill_enabled = ctx.context_store.is_some();

            match present_value(
                &name,
                &call_args,
                output,
                &child_ctx,
                spill_enabled,
                Some(limit),
            )
            .await
            {
                ToolOutcome::Ok { output, .. } => json!({ "tool": name, "result": output }),
                ToolOutcome::Error { message, .. } => json!({ "tool": name, "error": message }),
            }
        }
        ToolOutcome::Error { message, .. } => json!({ "tool": name, "error": message }),
    }
}
