//! Exhaustive conversions between `UiStreamChunk` and `StandardWire`.

use super::chunk::UiStreamChunk;
use super::wire_types::StandardWire;

impl StandardWire {
    pub(super) fn from_chunk(chunk: &UiStreamChunk) -> Self {
        match chunk.clone() {
            UiStreamChunk::Start {
                message_id,
                message_metadata,
            } => Self::Start {
                message_id,
                message_metadata,
            },
            UiStreamChunk::StartStep => Self::StartStep,
            UiStreamChunk::ReasoningStart {
                id,
                provider_metadata,
            } => Self::ReasoningStart {
                id,
                provider_metadata,
            },
            UiStreamChunk::ReasoningDelta {
                id,
                delta,
                provider_metadata,
            } => Self::ReasoningDelta {
                id,
                delta,
                provider_metadata,
            },
            UiStreamChunk::ReasoningEnd {
                id,
                provider_metadata,
            } => Self::ReasoningEnd {
                id,
                provider_metadata,
            },
            UiStreamChunk::TextStart {
                id,
                provider_metadata,
            } => Self::TextStart {
                id,
                provider_metadata,
            },
            UiStreamChunk::TextDelta {
                id,
                delta,
                provider_metadata,
            } => Self::TextDelta {
                id,
                delta,
                provider_metadata,
            },
            UiStreamChunk::TextEnd {
                id,
                citations,
                provider_metadata,
            } => Self::TextEnd {
                id,
                citations,
                provider_metadata,
            },
            UiStreamChunk::ToolInputStart {
                tool_call_id,
                tool_name,
                input_encoding,
                title,
                tool_metadata,
                dynamic,
                provider_executed,
                provider_metadata,
            } => Self::ToolInputStart {
                tool_call_id,
                tool_name,
                input_encoding,
                title,
                tool_metadata,
                dynamic,
                provider_executed,
                provider_metadata,
            },
            UiStreamChunk::ToolInputDelta {
                tool_call_id,
                input_text_delta,
            } => Self::ToolInputDelta {
                tool_call_id,
                input_text_delta,
            },
            UiStreamChunk::ToolInputAvailable {
                tool_call_id,
                tool_name,
                input,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            } => Self::ToolInputAvailable {
                tool_call_id,
                tool_name,
                input,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            },
            UiStreamChunk::ToolInputError {
                tool_call_id,
                tool_name,
                input,
                error_text,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            } => Self::ToolInputError {
                tool_call_id,
                tool_name,
                input,
                error_text,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            },
            UiStreamChunk::ToolOutputAvailable {
                tool_call_id,
                output,
                preliminary,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            } => Self::ToolOutputAvailable {
                tool_call_id,
                output,
                preliminary,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            },
            UiStreamChunk::ToolOutputError {
                tool_call_id,
                error_text,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            } => Self::ToolOutputError {
                tool_call_id,
                error_text,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            },
            UiStreamChunk::ToolApprovalRequest {
                tool_call_id,
                approval_id,
                approval_descriptor,
                input_schema_input,
                reason,
                is_automatic,
                signature,
            } => Self::ToolApprovalRequest {
                tool_call_id,
                approval_id,
                approval_descriptor,
                input_schema_input,
                reason,
                is_automatic,
                signature,
            },
            UiStreamChunk::ToolApprovalResponse {
                approval_id,
                approved,
                reason,
                provider_executed,
                provider_metadata,
            } => Self::ToolApprovalResponse {
                approval_id,
                approved,
                reason,
                provider_executed,
                provider_metadata,
            },
            UiStreamChunk::ToolOutputDenied { tool_call_id } => {
                Self::ToolOutputDenied { tool_call_id }
            }
            UiStreamChunk::SourceUrl {
                source_id,
                url,
                title,
                provider_metadata,
            } => Self::SourceUrl {
                source_id,
                url,
                title,
                provider_metadata,
            },
            UiStreamChunk::SourceDocument {
                source_id,
                media_type,
                title,
                filename,
                provider_metadata,
            } => Self::SourceDocument {
                source_id,
                media_type,
                title,
                filename,
                provider_metadata,
            },
            UiStreamChunk::File {
                url,
                media_type,
                provider_metadata,
            } => Self::File {
                url,
                media_type,
                provider_metadata,
            },
            UiStreamChunk::ReasoningFile {
                url,
                media_type,
                provider_metadata,
            } => Self::ReasoningFile {
                url,
                media_type,
                provider_metadata,
            },
            UiStreamChunk::Custom {
                kind,
                provider_metadata,
            } => Self::Custom {
                kind,
                provider_metadata,
            },
            UiStreamChunk::SteeringMessage { id, parts } => Self::SteeringMessage { id, parts },
            UiStreamChunk::FinishStep => Self::FinishStep,
            UiStreamChunk::Finish {
                finish_reason,
                message_metadata,
            } => Self::Finish {
                finish_reason,
                message_metadata,
            },
            UiStreamChunk::Error { error_text } => Self::Error { error_text },
            UiStreamChunk::Abort { reason } => Self::Abort { reason },
            UiStreamChunk::MessageMetadata { message_metadata } => {
                Self::MessageMetadata { message_metadata }
            }
            UiStreamChunk::ResetStep => Self::ResetStep,
            UiStreamChunk::Data { .. } => unreachable!("data chunks handled by serde_wire"),
        }
    }
}
