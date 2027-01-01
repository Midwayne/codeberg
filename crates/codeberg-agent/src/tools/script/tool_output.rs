//! Output shaping, sink creation, and `ContextStore` spilling helpers for `run_script`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::file_sink::FileSink;
use super::output::{MemorySink, OutputSink, SinkResult};
use super::process::PythonResult;
use crate::context::spill_if_large;
use crate::tools::core::{ToolCallContext, ToolOutcome};

/// JSON result emitted by `run_script`, matching `agent/src/core/script/tool.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptOutput {
    pub exit_code: Option<i32>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<PathBuf>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<u64>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_preview: Option<String>,

    pub tool_calls: usize,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
}

/// Creates a streaming file sink when `output_to_file` is true, else a memory sink.
pub(super) async fn create_sink(
    output_to_file: bool,
    ctx: &ToolCallContext,
) -> Result<OutputSink, ToolOutcome> {
    if !output_to_file {
        return Ok(OutputSink::Memory(MemorySink::new()));
    }

    let Some(store) = ctx.context_store.as_ref() else {
        return Err(ToolOutcome::error(
            "context_store_unavailable",
            "output_to_file requires an active ContextStore.",
        ));
    };

    match FileSink::create(store).await {
        Ok(file_sink) => Ok(OutputSink::File(file_sink)),
        Err(err) => Err(ToolOutcome::error("script_io_error", err.to_string())),
    }
}

/// Converts a completed [`PythonResult`] into JSON, spilling oversized inline output.
pub(super) async fn finalize_output(
    result: PythonResult,
    tool_calls: usize,
    spill_limit: usize,
    ctx: &ToolCallContext,
) -> ToolOutcome {
    let payload = match result.output {
        SinkResult::Inline { output } => {
            let final_text = match ctx.context_store.as_ref() {
                Some(store) => {
                    match spill_if_large(store, "run_script", &output, Some(spill_limit), None)
                        .await
                    {
                        Ok(Some(preview)) => preview,
                        Ok(None) | Err(_) => output,
                    }
                }
                None => output,
            };

            ScriptOutput {
                exit_code: result.exit_code,
                output: Some(final_text),
                output_file: None,
                output_bytes: None,
                output_preview: None,
                tool_calls,
                timed_out: result.timed_out.then_some(true),
            }
        }
        SinkResult::File {
            path,
            bytes,
            preview,
        } => ScriptOutput {
            exit_code: result.exit_code,
            output: None,
            output_file: Some(path),
            output_bytes: Some(bytes),
            output_preview: Some(preview),
            tool_calls,
            timed_out: result.timed_out.then_some(true),
        },
    };

    match serde_json::to_value(payload) {
        Ok(value) => ToolOutcome::ok(value),
        Err(err) => ToolOutcome::error("script_serialization_error", err.to_string()),
    }
}
