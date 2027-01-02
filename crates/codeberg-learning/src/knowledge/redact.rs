//! Zero-dependency secret redaction mirroring `agent/src/core/learning/redact.ts`.

use codeberg_llm::sanitize_error_message;
use serde_json::{Map, Value};

use crate::knowledge::redact_line::redact_line;

const PEM_BEGIN_MARKERS: [&str; 5] = [
    "-----BEGIN PRIVATE KEY-----",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----BEGIN EC PRIVATE KEY-----",
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    "-----BEGIN ENCRYPTED PRIVATE KEY-----",
];

const PEM_END_MARKERS: [&str; 5] = [
    "-----END PRIVATE KEY-----",
    "-----END RSA PRIVATE KEY-----",
    "-----END EC PRIVATE KEY-----",
    "-----END OPENSSH PRIVATE KEY-----",
    "-----END ENCRYPTED PRIVATE KEY-----",
];

const SENSITIVE_KEY_PARTS: [&str; 9] = [
    "api_key",
    "api-key",
    "apikey",
    "authorization",
    "cookie",
    "password",
    "secret",
    "token",
    "credential",
];

/// Redacts credentials, private keys, bearer tokens, and secret assignments in free-form text.
pub fn redact_text(input: &str) -> String {
    let without_keys = redact_pem_blocks(input);
    let mut lines = Vec::new();

    for line in without_keys.split('\n') {
        let stripped = line.strip_suffix('\r').unwrap_or(line);
        let ending = if line.ends_with('\r') { "\r" } else { "" };

        lines.push(format!("{}{ending}", redact_line(stripped)));
    }

    lines.join("\n")
}

/// Redacts an error message using `codeberg_llm::sanitize_error_message` after PEM scrubbing.
pub fn redact_error(raw: &str) -> String {
    let scrubbed = redact_pem_blocks(raw);
    sanitize_error_message(&scrubbed)
}

/// Recursively redacts sensitive object keys and free-form string values inside JSON.
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_text(text)),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());

            for (key, item) in map {
                let next = if is_sensitive_key(key) {
                    Value::String("[REDACTED]".to_owned())
                } else {
                    redact_json(item)
                };

                out.insert(key.clone(), next);
            }

            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();

    if matches!(
        lower.as_str(),
        "retrieved_tokens"
            | "input_tokens"
            | "output_tokens"
            | "token_usage"
            | "retrievedtokens"
            | "inputtokens"
            | "outputtokens"
            | "tokenusage"
            | "prompt_tokens"
            | "completion_tokens"
            | "reasoning_tokens"
            | "total_tokens"
    ) {
        return false;
    }

    SENSITIVE_KEY_PARTS.iter().any(|part| lower.contains(part))
        || lower.contains("private_key")
        || lower.contains("private-key")
}

fn redact_pem_blocks(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some((start, marker)) = find_earliest(rest, &PEM_BEGIN_MARKERS) {
        out.push_str(&rest[..start]);
        let after_begin = &rest[start + marker.len()..];

        let Some((end, end_marker)) = find_earliest(after_begin, &PEM_END_MARKERS) else {
            out.push_str("[REDACTED PRIVATE KEY]");
            return out;
        };

        out.push_str("[REDACTED PRIVATE KEY]");
        rest = &after_begin[end + end_marker.len()..];
    }

    out.push_str(rest);
    out
}

fn find_earliest<'a>(haystack: &str, needles: &[&'a str]) -> Option<(usize, &'a str)> {
    needles
        .iter()
        .filter_map(|needle| haystack.find(needle).map(|pos| (pos, *needle)))
        .min_by_key(|(pos, _)| *pos)
}
