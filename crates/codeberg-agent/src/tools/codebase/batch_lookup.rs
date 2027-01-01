//! Batched read-only index lookup tool calling `CodeSearchBackend::call_batch`.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::spill::present_value;
use super::timeout::run_with_timeout;
use crate::context::SPILL_CHARS;
use crate::tools::codebase_trait::CodeSearchBackend;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

/// Maximum calls allowed in one `batch_lookup` invocation.
pub const MAX_BATCH_CALLS: usize = 8;

/// Shared inline budget divided across results in one batch.
const BATCH_OUTPUT_CHARS: usize = 2 * SPILL_CHARS;

/// Floor below which a spill preview would not save space over the raw result.
const MIN_CALL_CHARS: usize = 4_000;

/// Runs up to eight read-only snapshot lookups against one consistent index snapshot.
pub struct BatchLookupTool {
    backend: Arc<dyn CodeSearchBackend>,
    batch_names: Vec<String>,
    timeout: Option<Duration>,
}

impl BatchLookupTool {
    /// Creates a `batch_lookup` executor advertising `batch_names`.
    pub fn new(
        backend: Arc<dyn CodeSearchBackend>,
        batch_names: Vec<String>,
        timeout: Option<Duration>,
    ) -> Self {
        Self {
            backend,
            batch_names,
            timeout,
        }
    }
}

#[async_trait]
impl ToolExecutor for BatchLookupTool {
    fn spec(&self) -> ToolSpec {
        let tool_schema = if self.batch_names.is_empty() {
            json!({ "type": "string", "description": "batchable lookup tool name" })
        } else {
            json!({
                "type": "string",
                "enum": self.batch_names,
                "description": "batchable lookup tool name"
            })
        };

        ToolSpec {
            name: "batch_lookup".to_owned(),
            description: format!(
                "Run up to {MAX_BATCH_CALLS} read-only index lookups against one consistent snapshot. \
                 Results return in call order; one failing call does not fail the others."
            ),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["calls"],
                "properties": {
                    "calls": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_BATCH_CALLS,
                        "items": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["tool"],
                            "properties": {
                                "tool": tool_schema,
                                "args": {
                                    "type": "object",
                                    "additionalProperties": true,
                                    "description": "arguments for that lookup tool"
                                }
                            }
                        }
                    }
                }
            }),
            read_only: true,
            title: Some("Batch lookup".to_owned()),
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let calls = match parse_calls(&args) {
            Ok(parsed) => parsed,
            Err(message) => return ToolOutcome::error("invalid_args", message),
        };
        let per_call_limit = MIN_CALL_CHARS.max(BATCH_OUTPUT_CHARS / calls.len().max(1));
        let backend = Arc::clone(&self.backend);

        run_with_timeout(
            "batch_lookup",
            self.timeout,
            &ctx.cancel,
            |cancel| async move {
                let results = match backend.call_batch(calls.clone(), cancel).await {
                    Ok(items) => items,
                    Err(err) => return ToolOutcome::error(err.code, err.message),
                };

                let mut output = Vec::with_capacity(results.len());

                for ((name, call_args), item) in calls.into_iter().zip(results) {
                    match item {
                        Ok(value) => {
                            let presented = present_value(
                                &name,
                                &call_args,
                                value,
                                ctx,
                                true,
                                Some(per_call_limit),
                            )
                            .await;

                            match presented {
                                ToolOutcome::Ok { output: val, .. } => {
                                    output.push(json!({ "tool": name, "result": val }));
                                }
                                ToolOutcome::Error { code, message } => {
                                    output.push(json!({
                                        "tool": name,
                                        "error": format!("{code}: {message}"),
                                    }));
                                }
                            }
                        }
                        Err(err) => {
                            output.push(json!({
                                "tool": name,
                                "error": format!("{}: {}", err.code, err.message),
                            }));
                        }
                    }
                }

                ToolOutcome::ok(Value::Array(output))
            },
        )
        .await
    }
}

fn parse_calls(args: &Value) -> Result<Vec<(String, Value)>, String> {
    let items = args
        .get("calls")
        .and_then(Value::as_array)
        .filter(|list| (1..=MAX_BATCH_CALLS).contains(&list.len()))
        .ok_or_else(|| format!("Provide between 1 and {MAX_BATCH_CALLS} lookup calls."))?;

    let mut calls = Vec::with_capacity(items.len());

    for item in items {
        let obj = item.as_object().ok_or_else(|| {
            "Each batch call must be an object with `tool` and `args`.".to_owned()
        })?;
        let name = obj
            .get("tool")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Each batch call must include a non-empty `tool` string.".to_owned())?;
        let call_args = obj
            .get("args")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

        if !call_args.is_object() {
            return Err(format!(
                "Arguments for batch call `{name}` must be a JSON object."
            ));
        }

        calls.push((name.to_owned(), call_args));
    }

    Ok(calls)
}
