//! Multimodal attachment validation (`POST /api/chat`) and base64 data-URL decoding.

use serde_json::Value;

const MAX_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;
const MAX_ATTACHMENT_BASE64_LEN: usize = (MAX_ATTACHMENT_BYTES * 4).div_ceil(3) + 4;

/// Validates every submitted `file` part against `inputs`, strict data-URL syntax, and 20 MB cap.
pub(crate) fn validate_chat_files(messages: &[Value], inputs: &[&str]) -> Result<(), String> {
    for message in messages {
        let Some(parts) = message.get("parts").and_then(Value::as_array) else {
            continue;
        };

        for part in parts {
            if part.get("type").and_then(Value::as_str) != Some("file") {
                continue;
            }

            validate_single_file(part, inputs)?;
        }
    }

    Ok(())
}

/// Parses a strict `data:<mediaType>;base64,<payload>` URL, returning `(<mediaType>, <payload>)`.
pub(crate) fn parse_base64_data_url<'a>(
    media_type: &str,
    url: &'a str,
) -> Option<(&'a str, &'a str)> {
    if media_type.is_empty() {
        return None;
    }

    let rest = url.strip_prefix("data:")?;
    let (mime, payload) = rest.split_once(";base64,")?;

    if mime != media_type || !is_valid_base64(payload) {
        return None;
    }

    Some((mime, payload))
}

/// Decodes standard RFC 4648 base64 payload bytes (rejecting invalid characters or lengths).
pub(crate) fn decode_base64(payload: &str) -> Option<Vec<u8>> {
    if payload.is_empty() {
        return Some(Vec::new());
    }

    let bytes = payload.as_bytes();

    if bytes.len() % 4 == 1 {
        return None;
    }

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;

    for &byte in bytes {
        if byte == b'=' {
            break;
        }

        let val = decode_b64_char(byte)?;
        buf = (buf << 6) | u32::from(val);
        bits += 6;

        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }

    Some(out)
}

fn validate_single_file(part: &Value, inputs: &[&str]) -> Result<(), String> {
    let media_type = part.get("mediaType").and_then(Value::as_str);
    let required = media_type.and_then(required_input_kind);

    if !required.is_some_and(|need| inputs.contains(&need)) {
        let label = media_type.unwrap_or("unknown");
        return Err(format!("selected model does not support {label} files"));
    }

    let mime = media_type.unwrap_or_default();
    let Some((_, payload)) = part
        .get("url")
        .and_then(Value::as_str)
        .and_then(|url| parse_base64_data_url(mime, url))
    else {
        return Err("files must be base64 data URLs matching their media type".to_owned());
    };

    if payload.len() > MAX_ATTACHMENT_BASE64_LEN
        || decoded_base64_len(payload) > MAX_ATTACHMENT_BYTES
    {
        return Err("files must be 20 MB or smaller".to_owned());
    }

    Ok(())
}

fn required_input_kind(mime: &str) -> Option<&'static str> {
    if mime.starts_with("image/") {
        Some("vision")
    } else if mime.starts_with("audio/") {
        Some("audio")
    } else if mime.starts_with("video/") {
        Some("video")
    } else if mime == "application/pdf" {
        Some("pdf")
    } else {
        None
    }
}

fn is_valid_base64(payload: &str) -> bool {
    let bytes = payload.as_bytes();
    let trimmed = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="))
        .unwrap_or(bytes);

    trimmed
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
}

fn decoded_base64_len(payload: &str) -> usize {
    let padding = payload.bytes().rev().take_while(|&b| b == b'=').count();
    let full = (payload.len() / 4) * 3;
    full.saturating_sub(padding)
}

fn decode_b64_char(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
