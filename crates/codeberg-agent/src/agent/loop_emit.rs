//! Tool-result emission and terminal chunk finalization for `AgentLoop`.

use codeberg_llm::{FinishReason, Message};
use serde_json::json;

use crate::agent::parallel_tools::ExecutedToolCall;
use crate::agent::results::{
    to_performance, AgentEventSink, AgentRunResult, StepUsage, ToolObservation,
};
use crate::stream_v1::UiStreamChunk;
use crate::tools::ToolOutcome;

/// Streams ordered tool outputs, appends tool-result messages, and records observations.
pub(crate) async fn emit_tool_results(
    executed: Vec<ExecutedToolCall>,
    messages: &mut Vec<Message>,
    observations: &mut Vec<ToolObservation>,
    sink: &dyn AgentEventSink,
) {
    for result in executed {
        match &result.outcome {
            ToolOutcome::Ok {
                output,
                preliminary,
            } => {
                sink.on_chunk(UiStreamChunk::ToolOutputAvailable {
                    tool_call_id: result.call.id.clone(),
                    output: output.clone(),
                    preliminary: preliminary.then_some(true),
                    dynamic: None,
                    provider_executed: None,
                    tool_metadata: None,
                    provider_metadata: None,
                })
                .await;
                messages.push(Message::tool_result(
                    result.call.id.clone(),
                    Some(result.call.name.clone()),
                    output.clone(),
                    false,
                ));
            }
            ToolOutcome::Error { code, message } => {
                let error_text = format!("{code}: {message}");
                sink.on_chunk(UiStreamChunk::ToolOutputError {
                    tool_call_id: result.call.id.clone(),
                    error_text,
                    dynamic: None,
                    provider_executed: None,
                    tool_metadata: None,
                    provider_metadata: None,
                })
                .await;
                messages.push(Message::tool_result(
                    result.call.id.clone(),
                    Some(result.call.name.clone()),
                    json!({ "code": code, "message": message }),
                    true,
                ));
            }
        }

        sink.on_tool_observation(result.observation.clone()).await;
        observations.push(result.observation);
    }
}

/// Emits the closing `abort` or `finish` chunk and assembles `AgentRunResult`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn finalize_turn(
    cancelled: bool,
    emit_finish: bool,
    finish_reason: FinishReason,
    text: String,
    messages: Vec<Message>,
    steps: usize,
    step_usages: Vec<StepUsage>,
    tool_observations: Vec<ToolObservation>,
    total_ms: u64,
    sink: &dyn AgentEventSink,
) -> AgentRunResult {
    if cancelled {
        sink.on_chunk(UiStreamChunk::Abort {
            reason: Some("Cancelled".to_owned()),
        })
        .await;
    } else if emit_finish {
        sink.on_chunk(UiStreamChunk::Finish {
            finish_reason: Some(finish_reason_wire(finish_reason).to_owned()),
            message_metadata: None,
        })
        .await;
    }

    let total_out: u64 = step_usages.iter().map(|u| u.usage.output_tokens).sum();
    let tps =
        (total_ms > 0 && total_out > 0).then_some((total_out as f64) / (total_ms as f64 / 1_000.0));

    AgentRunResult {
        text,
        messages,
        steps,
        finish_reason,
        cancelled,
        step_usages,
        tool_observations,
        sources: Vec::new(),
        performance: to_performance(Some(total_ms), tps),
    }
}

/// Maps `FinishReason` to its kebab-case UI Message Stream v1 wire value.
pub(crate) fn finish_reason_wire(reason: FinishReason) -> &'static str {
    match reason {
        FinishReason::Stop => "stop",
        FinishReason::Length => "length",
        FinishReason::ToolCalls => "tool-calls",
        FinishReason::ContentFilter => "content-filter",
        FinishReason::Error => "error",
        FinishReason::Other => "other",
    }
}
