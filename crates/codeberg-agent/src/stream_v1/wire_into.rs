//! Exhaustive conversion from `StandardWire` back into `UiStreamChunk`.

use super::chunk::UiStreamChunk;
use super::wire_types::StandardWire;

impl StandardWire {
    pub(super) fn into_chunk(self) -> UiStreamChunk {
        match self {
            Self::Start {
                message_id,
                message_metadata,
            } => UiStreamChunk::Start {
                message_id,
                message_metadata,
            },
            Self::StartStep => UiStreamChunk::StartStep,
            Self::ReasoningStart {
                id,
                provider_metadata,
            } => UiStreamChunk::ReasoningStart {
                id,
                provider_metadata,
            },
            Self::ReasoningDelta {
                id,
                delta,
                provider_metadata,
            } => UiStreamChunk::ReasoningDelta {
                id,
                delta,
                provider_metadata,
            },
            Self::ReasoningEnd {
                id,
                provider_metadata,
            } => UiStreamChunk::ReasoningEnd {
                id,
                provider_metadata,
            },
            Self::TextStart {
                id,
                provider_metadata,
            } => UiStreamChunk::TextStart {
                id,
                provider_metadata,
            },
            Self::TextDelta {
                id,
                delta,
                provider_metadata,
            } => UiStreamChunk::TextDelta {
                id,
                delta,
                provider_metadata,
            },
            Self::TextEnd {
                id,
                citations,
                provider_metadata,
            } => UiStreamChunk::TextEnd {
                id,
                citations,
                provider_metadata,
            },
            Self::ToolInputStart {
                tool_call_id,
                tool_name,
                input_encoding,
                title,
                tool_metadata,
                dynamic,
                provider_executed,
                provider_metadata,
            } => UiStreamChunk::ToolInputStart {
                tool_call_id,
                tool_name,
                input_encoding,
                title,
                tool_metadata,
                dynamic,
                provider_executed,
                provider_metadata,
            },
            Self::ToolInputDelta {
                tool_call_id,
                input_text_delta,
            } => UiStreamChunk::ToolInputDelta {
                tool_call_id,
                input_text_delta,
            },
            Self::ToolInputAvailable {
                tool_call_id,
                tool_name,
                input,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            } => UiStreamChunk::ToolInputAvailable {
                tool_call_id,
                tool_name,
                input,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            },
            Self::ToolInputError {
                tool_call_id,
                tool_name,
                input,
                error_text,
                dynamic,
                provider_executed,
                title,
                tool_metadata,
                provider_metadata,
            } => UiStreamChunk::ToolInputError {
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
            Self::ToolOutputAvailable {
                tool_call_id,
                output,
                preliminary,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            } => UiStreamChunk::ToolOutputAvailable {
                tool_call_id,
                output,
                preliminary,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            },
            Self::ToolOutputError {
                tool_call_id,
                error_text,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            } => UiStreamChunk::ToolOutputError {
                tool_call_id,
                error_text,
                dynamic,
                provider_executed,
                tool_metadata,
                provider_metadata,
            },
            Self::ToolApprovalRequest {
                tool_call_id,
                approval_id,
                approval_descriptor,
                input_schema_input,
                reason,
                is_automatic,
                signature,
            } => UiStreamChunk::ToolApprovalRequest {
                tool_call_id,
                approval_id,
                approval_descriptor,
                input_schema_input,
                reason,
                is_automatic,
                signature,
            },
            Self::ToolApprovalResponse {
                approval_id,
                approved,
                reason,
                provider_executed,
                provider_metadata,
            } => UiStreamChunk::ToolApprovalResponse {
                approval_id,
                approved,
                reason,
                provider_executed,
                provider_metadata,
            },
            Self::ToolOutputDenied { tool_call_id } => {
                UiStreamChunk::ToolOutputDenied { tool_call_id }
            }
            Self::SourceUrl {
                source_id,
                url,
                title,
                provider_metadata,
            } => UiStreamChunk::SourceUrl {
                source_id,
                url,
                title,
                provider_metadata,
            },
            Self::SourceDocument {
                source_id,
                media_type,
                title,
                filename,
                provider_metadata,
            } => UiStreamChunk::SourceDocument {
                source_id,
                media_type,
                title,
                filename,
                provider_metadata,
            },
            Self::File {
                url,
                media_type,
                provider_metadata,
            } => UiStreamChunk::File {
                url,
                media_type,
                provider_metadata,
            },
            Self::ReasoningFile {
                url,
                media_type,
                provider_metadata,
            } => UiStreamChunk::ReasoningFile {
                url,
                media_type,
                provider_metadata,
            },
            Self::Custom {
                kind,
                provider_metadata,
            } => UiStreamChunk::Custom {
                kind,
                provider_metadata,
            },
            Self::SteeringMessage { id, parts } => UiStreamChunk::SteeringMessage { id, parts },
            Self::FinishStep => UiStreamChunk::FinishStep,
            Self::Finish {
                finish_reason,
                message_metadata,
            } => UiStreamChunk::Finish {
                finish_reason,
                message_metadata,
            },
            Self::Error { error_text } => UiStreamChunk::Error { error_text },
            Self::Abort { reason } => UiStreamChunk::Abort { reason },
            Self::MessageMetadata { message_metadata } => {
                UiStreamChunk::MessageMetadata { message_metadata }
            }
            Self::ResetStep => UiStreamChunk::ResetStep,
        }
    }
}
