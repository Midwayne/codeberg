//! Converts compacted `BudgetMessage` items back into `codeberg_llm::Message` values.

use codeberg_llm::{ContentBlock, Message, Role, SystemBlock};
use serde_json::Value;

use crate::budget::{BudgetFileData, BudgetMessage, BudgetPart, BudgetRole, BudgetToolOutput};

/// Converts non-system `BudgetMessage` items back into `codeberg_llm::Message` values.
pub(crate) fn from_budget_messages(
    prompt: &[BudgetMessage],
    original_system: &[SystemBlock],
) -> (Vec<SystemBlock>, Vec<Message>) {
    let mut messages = Vec::new();

    for message in prompt {
        if message.role == BudgetRole::System {
            continue;
        }

        let role = match message.role {
            BudgetRole::User => Role::User,
            BudgetRole::Assistant => Role::Assistant,
            BudgetRole::Tool => Role::Tool,
            BudgetRole::System => unreachable!(),
        };

        let content = message
            .content
            .iter()
            .filter_map(from_budget_part)
            .collect();

        messages.push(Message {
            role,
            content,
            cache_control: None,
        });
    }

    (original_system.to_vec(), messages)
}

fn from_budget_part(part: &BudgetPart) -> Option<ContentBlock> {
    match part {
        BudgetPart::Text { text } => Some(ContentBlock::Text { text: text.clone() }),
        BudgetPart::Reasoning { text, signature } => Some(ContentBlock::Reasoning {
            text: text.clone(),
            signature: signature.clone(),
        }),
        BudgetPart::RedactedReasoning { data } => {
            Some(ContentBlock::RedactedReasoning { data: data.clone() })
        }
        BudgetPart::ToolCall {
            tool_call_id,
            tool_name,
            input,
            thought_signatures,
        } => Some(ContentBlock::ToolCall {
            id: tool_call_id.clone(),
            name: tool_name.clone(),
            arguments: input.clone(),
            thought_signatures: thought_signatures.clone(),
        }),
        BudgetPart::ToolResult {
            tool_call_id,
            tool_name,
            output,
        } => {
            let (content, is_error) = match output {
                BudgetToolOutput::Text { value } => (Value::String(value.clone()), false),
                BudgetToolOutput::ErrorText { value } => (Value::String(value.clone()), true),
                BudgetToolOutput::Json { value } => (value.clone(), false),
                BudgetToolOutput::ErrorJson { value } => (value.clone(), true),
                BudgetToolOutput::ExecutionDenied { reason } => (
                    Value::String(reason.clone().unwrap_or_else(|| "denied".to_owned())),
                    true,
                ),
                BudgetToolOutput::Content { value } => {
                    (serde_json::to_value(value).unwrap_or(Value::Null), false)
                }
            };

            Some(ContentBlock::ToolResult {
                call_id: tool_call_id.clone(),
                name: (!tool_name.is_empty()).then(|| tool_name.clone()),
                content,
                is_error,
            })
        }
        BudgetPart::File { media_type, data } => {
            let (data_base64, url) = match data {
                BudgetFileData::Base64 { data } => (Some(data.clone()), None),
                BudgetFileData::Text { text } => (None, Some(text.clone())),
                BudgetFileData::Bytes { .. } => (None, None),
            };

            Some(ContentBlock::Image {
                media_type: media_type.clone(),
                data_base64,
                url,
            })
        }
        BudgetPart::ReasoningFile { .. }
        | BudgetPart::Custom { .. }
        | BudgetPart::ToolApprovalResponse { .. } => None,
    }
}
