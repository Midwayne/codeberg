//! Secret redaction applied before persisting events, datasets, jobs, and evaluation reports.

use serde_json::{Map, Value};

use super::redact_patterns::{redact_bearer_tokens, redact_kv_secrets, redact_prefixed_tokens};

const PRIVATE_KEY_BEGIN: &str = "-----BEGIN ";
const PRIVATE_KEY_END: &str = "-----END ";

/// Recursively redacts API keys, tokens, private keys, and secret-bearing object fields.
pub fn redact_secrets(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_str(text)),
        Value::Array(items) => Value::Array(items.iter().map(redact_secrets).collect()),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());

            for (key, item) in map {
                let redacted = if is_sensitive_key(key) {
                    Value::String("[REDACTED]".to_owned())
                } else {
                    redact_secrets(item)
                };

                out.insert(key.clone(), redacted);
            }

            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Redacts common credential patterns inside a plain text string.
pub fn redact_str(input: &str) -> String {
    let step1 = redact_private_keys(input);
    let step2 = redact_prefixed_tokens(&step1);
    let step3 = redact_bearer_tokens(&step2);
    let step4 = redact_header_values(&step3);

    redact_kv_secrets(&step4)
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

    [
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "cookie",
        "password",
        "secret",
        "token",
        "private_key",
        "private-key",
        "privatekey",
        "credential",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn redact_private_keys(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find(PRIVATE_KEY_BEGIN) {
        out.push_str(&rest[..start]);
        let after_begin = &rest[start..];
        let header_end = after_begin.find('\n').unwrap_or(after_begin.len());
        let header = &after_begin[..header_end];

        if let Some(end_marker) = after_begin.find(PRIVATE_KEY_END) {
            let tail = &after_begin[end_marker..];

            if let Some(close) = tail.find("-----").and_then(|offset| {
                let after = &tail[offset + 5..];
                after.find("-----").map(|end| offset + 5 + end + 5)
            }) {
                out.push_str("[REDACTED PRIVATE KEY]");
                rest = &tail[close..];
                continue;
            }
        }

        if header.contains("PRIVATE KEY-----") {
            out.push_str("[REDACTED PRIVATE KEY]");
            return out;
        }

        out.push_str(PRIVATE_KEY_BEGIN);
        rest = &rest[start + PRIVATE_KEY_BEGIN.len()..];
    }

    out.push_str(rest);
    out
}

fn redact_header_values(input: &str) -> String {
    input
        .split('\n')
        .map(|line| {
            let lower = line.to_ascii_lowercase();

            for header in [
                "proxy-authorization:",
                "authorization:",
                "x-api-key:",
                "set-cookie:",
            ] {
                if let Some(pos) = lower.find(header) {
                    return format!("{} [REDACTED]", &line[..pos + header.len()]);
                }
            }

            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
