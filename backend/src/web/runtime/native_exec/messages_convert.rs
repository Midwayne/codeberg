//! Conversion from stored `UIMessage` JSON arrays into `codeberg_llm::Message` histories.

use codeberg_agent::hooks::{HookMessage, HookPart};
use codeberg_llm::{ContentBlock, Message, Role};
use serde_json::{json, Value};

use super::attachments::{decode_base64, parse_base64_data_url};

pub(super) fn to_hook_messages(raw_messages: &[Value]) -> Vec<HookMessage> {
    raw_messages
        .iter()
        .map(|msg| {
            let role = msg
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("user")
                .to_owned();
            let parts = msg
                .get("parts")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|part| match part.get("type").and_then(Value::as_str) {
                            Some("text") => HookPart::Text {
                                text: part
                                    .get("text")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                            },
                            _ => HookPart::Other {
                                value: part.clone(),
                            },
                        })
                        .collect()
                })
                .unwrap_or_default();

            HookMessage { role, parts }
        })
        .collect()
}

pub(crate) fn convert_messages(raw_messages: &[Value], rewritten: &[HookMessage]) -> Vec<Message> {
    let mut out = Vec::new();
    let last_user_idx = rewritten.iter().rposition(|msg| msg.role == "user");

    for (idx, raw) in raw_messages.iter().enumerate() {
        let role = raw.get("role").and_then(Value::as_str).unwrap_or("user");
        let parts = raw
            .get("parts")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        match role {
            "user" => {
                let mut blocks = Vec::new();

                if Some(idx) == last_user_idx {
                    push_rewritten_user_parts(rewritten.get(idx), &mut blocks);
                } else {
                    push_raw_user_parts(parts, &mut blocks);
                }

                if !blocks.is_empty() {
                    out.push(Message {
                        role: Role::User,
                        content: blocks,
                        cache_control: None,
                    });
                }
            }
            "assistant" => convert_assistant_message(parts, &mut out),
            _ => {}
        }
    }

    out
}

fn push_rewritten_user_parts(hook_msg: Option<&HookMessage>, blocks: &mut Vec<ContentBlock>) {
    let Some(msg) = hook_msg else {
        return;
    };

    for part in &msg.parts {
        match part {
            HookPart::Text { text } if !text.is_empty() => {
                blocks.push(ContentBlock::Text { text: text.clone() });
            }
            HookPart::Other { value } => push_non_text_user_part(value, blocks),
            HookPart::Text { .. } => {}
        }
    }
}

fn push_raw_user_parts(parts: &[Value], blocks: &mut Vec<ContentBlock>) {
    for part in parts {
        if part.get("type").and_then(Value::as_str) == Some("text") {
            let text = part.get("text").and_then(Value::as_str).unwrap_or_default();

            if !text.is_empty() {
                blocks.push(ContentBlock::Text {
                    text: text.to_owned(),
                });
            }
        } else {
            push_non_text_user_part(part, blocks);
        }
    }
}

fn push_non_text_user_part(part: &Value, blocks: &mut Vec<ContentBlock>) {
    if part.get("type").and_then(Value::as_str) != Some("file") {
        return;
    }

    let media_type = part
        .get("mediaType")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let url = part.get("url").and_then(Value::as_str).unwrap_or_default();

    let Some((mime, data)) = parse_base64_data_url(media_type, url) else {
        return;
    };

    if mime.starts_with("image/")
        || mime == "application/pdf"
        || mime.starts_with("audio/")
        || mime.starts_with("video/")
    {
        blocks.push(ContentBlock::Image {
            media_type: mime.to_owned(),
            data_base64: Some(data.to_owned()),
            url: None,
        });
    } else if mime.starts_with("text/") {
        if let Some(decoded) = decode_base64(data) {
            let text = String::from_utf8_lossy(&decoded).into_owned();

            if !text.is_empty() {
                blocks.push(ContentBlock::Text { text });
            }
        }
    }
}

fn convert_assistant_message(parts: &[Value], out: &mut Vec<Message>) {
    let mut blocks = Vec::new();
    let mut tool_results = Vec::new();

    for part in parts {
        let kind = part.get("type").and_then(Value::as_str).unwrap_or_default();

        match kind {
            "step-start" => flush_assistant_step(&mut blocks, &mut tool_results, out),
            "text" => {
                let text = part.get("text").and_then(Value::as_str).unwrap_or_default();

                if !text.is_empty() {
                    blocks.push(ContentBlock::Text {
                        text: text.to_owned(),
                    });
                }
            }
            "reasoning" => {
                let text = part.get("text").and_then(Value::as_str).unwrap_or_default();

                if !text.is_empty() {
                    blocks.push(ContentBlock::Reasoning {
                        text: text.to_owned(),
                        signature: None,
                    });
                }
            }
            other if other == "dynamic-tool" || other.starts_with("tool-") => {
                push_assistant_tool_part(part, other, &mut blocks, &mut tool_results);
            }
            _ => {}
        }
    }

    flush_assistant_step(&mut blocks, &mut tool_results, out);
}

fn flush_assistant_step(
    blocks: &mut Vec<ContentBlock>,
    tool_results: &mut Vec<Message>,
    out: &mut Vec<Message>,
) {
    if !blocks.is_empty() {
        out.push(Message::assistant(std::mem::take(blocks)));
    }

    out.extend(std::mem::take(tool_results));
}

fn push_assistant_tool_part(
    part: &Value,
    part_type: &str,
    blocks: &mut Vec<ContentBlock>,
    tool_results: &mut Vec<Message>,
) {
    let Some(call_id) = part.get("toolCallId").and_then(Value::as_str) else {
        return;
    };
    let state = part.get("state").and_then(Value::as_str);

    if matches!(state, Some("input-streaming")) {
        return;
    }

    let tool_name = part
        .get("toolName")
        .and_then(Value::as_str)
        .or_else(|| part_type.strip_prefix("tool-"))
        .unwrap_or("tool");
    let input = part.get("input").cloned().unwrap_or_else(|| json!({}));

    blocks.push(ContentBlock::ToolCall {
        id: call_id.to_owned(),
        name: tool_name.to_owned(),
        arguments: input,
        thought_signatures: Vec::new(),
    });

    match state {
        Some("output-available") => {
            let output = part.get("output").cloned().unwrap_or(Value::Null);
            tool_results.push(Message::tool_result(
                call_id.to_owned(),
                Some(tool_name.to_owned()),
                output,
                false,
            ));
        }
        Some("output-error") => {
            let msg = part
                .get("errorText")
                .and_then(Value::as_str)
                .unwrap_or("tool error");
            tool_results.push(Message::tool_result(
                call_id.to_owned(),
                Some(tool_name.to_owned()),
                json!({ "error": msg }),
                true,
            ));
        }
        _ => {
            tool_results.push(Message::tool_result(
                call_id.to_owned(),
                Some(tool_name.to_owned()),
                json!({ "error": "Tool call was interrupted before producing output." }),
                true,
            ));
        }
    }
}
