//! Large tool-output spilling and structured `ToolObservation` construction.

use std::time::Duration;

use crate::agent::parallel_tools::{ExecutedToolCall, PendingToolCall};
use crate::agent::results::ToolObservation;
use crate::context::{is_spill_preview, present_tool_output, ContextStore};
use crate::tools::ToolOutcome;

/// Spills oversized tool outputs to `store` and reports whether spilling occurred.
pub(crate) async fn apply_context_spilling(
    outcome: ToolOutcome,
    call: &PendingToolCall,
    store: Option<&ContextStore>,
    limit: Option<usize>,
) -> (ToolOutcome, bool) {
    let ToolOutcome::Ok {
        output,
        preliminary,
    } = outcome
    else {
        return (outcome, false);
    };

    let Some(store) = store else {
        return (
            ToolOutcome::Ok {
                output,
                preliminary,
            },
            false,
        );
    };

    let was_preview = output.as_str().is_some_and(is_spill_preview);

    match present_tool_output(store, &call.name, &call.arguments, output.clone(), limit).await {
        Ok(presented) => {
            let spilled = !was_preview && presented.as_str().is_some_and(is_spill_preview);

            (
                ToolOutcome::Ok {
                    output: presented,
                    preliminary,
                },
                spilled,
            )
        }
        Err(_) => (
            ToolOutcome::Ok {
                output,
                preliminary,
            },
            false,
        ),
    }
}

/// Builds a structured observation record for a completed tool call.
pub(crate) fn build_observation(
    call: &PendingToolCall,
    outcome: &ToolOutcome,
    step_number: usize,
    duration_ms: u64,
    spilled: bool,
) -> ToolObservation {
    match outcome {
        ToolOutcome::Ok { output, .. } => ToolObservation {
            step_number,
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            input: call.arguments.clone(),
            output: Some(output.clone()),
            error_code: None,
            error_message: None,
            duration_ms,
            spilled,
        },
        ToolOutcome::Error { code, message } => ToolObservation {
            step_number,
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            input: call.arguments.clone(),
            output: None,
            error_code: Some(code.clone()),
            error_message: Some(message.clone()),
            duration_ms,
            spilled: false,
        },
    }
}

/// Constructs a cancelled result with matching observation metadata.
pub(crate) fn cancelled_result(
    call: PendingToolCall,
    step_number: usize,
    duration_ms: u64,
) -> ExecutedToolCall {
    let outcome = ToolOutcome::error("cancelled", format!("{} was cancelled.", call.name));
    let observation = build_observation(&call, &outcome, step_number, duration_ms, false);

    ExecutedToolCall {
        call,
        outcome,
        observation,
    }
}

/// Formats a timeout duration cleanly for user- and model-facing error messages.
pub(crate) fn format_duration(duration: Duration) -> String {
    let ms = duration.as_millis();

    if ms < 1_000 {
        return format!("{ms} ms");
    }

    if ms.is_multiple_of(60_000) {
        let minutes = ms / 60_000;
        let suffix = if minutes == 1 { "" } else { "s" };

        return format!("{minutes} minute{suffix}");
    }

    format!("{} seconds", (ms as f64 / 1_000.0).round() as u64)
}
