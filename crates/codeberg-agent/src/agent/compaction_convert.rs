//! Converts `codeberg_llm::ModelRequest` into `crate::budget::BudgetRequest`.

use codeberg_llm::{ContentBlock, Message, ModelRequest, Role, ToolDefinition};
use serde_json::{json, Value};

use crate::budget::{
    BudgetFileData, BudgetMessage, BudgetPart, BudgetRequest, BudgetRole, BudgetToolOutput,
};

/// Converts a `ModelRequest` into a provider-independent `BudgetRequest`.
pub fn to_budget_request(req: &ModelRequest) -> BudgetRequest {
    let mut prompt = Vec::with_capacity(req.system.len() + req.messages.len());

    for block in &req.system {
        prompt.push(BudgetMessage {
            role: BudgetRole::System,
            content: vec![BudgetPart::Text {
                text: block.text.clone(),
            }],
            provider_options: None,
        });
    }

    for message in &req.messages {
        prompt.push(to_budget_message(message));
    }

    let tools = req.tools.iter().map(tool_schema_json).collect();

    BudgetRequest {
        prompt,
        tools,
        response_format: None,
        tool_choice: None,
        max_output_tokens: req.max_tokens.map(|v| v as usize),
    }
}

fn to_budget_message(message: &Message) -> BudgetMessage {
    let role = match message.role {
        Role::User => BudgetRole::User,
        Role::Assistant => BudgetRole::Assistant,
        Role::Tool => BudgetRole::Tool,
    };

    let content = message.content.iter().map(to_budget_part).collect();

    BudgetMessage {
        role,
        content,
        provider_options: None,
    }
}

fn to_budget_part(block: &ContentBlock) -> BudgetPart {
    match block {
        ContentBlock::Text { text } => BudgetPart::Text { text: text.clone() },
        ContentBlock::Image {
            media_type,
            data_base64,
            url,
        } => {
            let data = match (data_base64, url) {
                (Some(b64), _) => BudgetFileData::Base64 { data: b64.clone() },
                (None, Some(link)) => BudgetFileData::Text { text: link.clone() },
                (None, None) => BudgetFileData::Bytes { byte_len: 0 },
            };

            BudgetPart::File {
                media_type: media_type.clone(),
                data,
            }
        }
        ContentBlock::Reasoning { text, signature } => BudgetPart::Reasoning {
            text: text.clone(),
            signature: signature.clone(),
        },
        ContentBlock::RedactedReasoning { data } => {
            BudgetPart::RedactedReasoning { data: data.clone() }
        }
        ContentBlock::ToolCall {
            id,
            name,
            arguments,
            thought_signatures,
        } => BudgetPart::ToolCall {
            tool_call_id: id.clone(),
            tool_name: name.clone(),
            input: arguments.clone(),
            thought_signatures: thought_signatures.clone(),
        },
        ContentBlock::ToolResult {
            call_id,
            name,
            content,
            is_error,
        } => {
            let output = match (content, *is_error) {
                (Value::String(text), false) => BudgetToolOutput::Text {
                    value: text.clone(),
                },
                (Value::String(text), true) => BudgetToolOutput::ErrorText {
                    value: text.clone(),
                },
                (value, false) => BudgetToolOutput::Json {
                    value: value.clone(),
                },
                (value, true) => BudgetToolOutput::ErrorJson {
                    value: value.clone(),
                },
            };

            BudgetPart::ToolResult {
                tool_call_id: call_id.clone(),
                tool_name: name.clone().unwrap_or_default(),
                output,
            }
        }
    }
}

fn tool_schema_json(def: &ToolDefinition) -> Value {
    json!({
        "type": "function",
        "name": def.name,
        "description": def.description,
        "inputSchema": def.input_schema,
    })
}
