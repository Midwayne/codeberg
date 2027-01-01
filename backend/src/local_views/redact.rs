use regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;

struct Patterns {
    private_key: Regex,
    api_prefix: Regex,
    bearer: Regex,
    header: Regex,
    assignment: Regex,
    sensitive_key: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();

    PATTERNS.get_or_init(|| Patterns {
        private_key: Regex::new(
            r"(?s)-----BEGIN (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----.*?-----END (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----",
        )
        .expect("valid private key regex"),
        api_prefix: Regex::new(r"\b(?:sk|rk|pk)-(?:ant-)?[A-Za-z0-9_-]{12,}\b")
            .expect("valid api key regex"),
        bearer: Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]+=*\b")
            .expect("valid bearer regex"),
        header: Regex::new(
            r"(?i)\b((?:authorization|proxy-authorization|x-api-key|set-cookie)\s*:\s*)[^\r\n]+",
        )
        .expect("valid header regex"),
        assignment: Regex::new(
            r"(?i)\b((?:[A-Z0-9_]*(?:API_KEY|TOKEN|PASSWORD|SECRET|PRIVATE_KEY|CREDENTIAL)[A-Z0-9_]*|api[_-]?key|token|password|secret)\s*[:=]\s*)[^\s,;]+",
        )
        .expect("valid assignment regex"),
        sensitive_key: Regex::new(
            r"(?i)(?:api[_-]?key|authorization|cookie|password|secret|token|private[_-]?key|credential)",
        )
        .expect("valid sensitive key regex"),
    })
}

/// Redact secret patterns in free-form strings (matching `agent/src/core/learning/redact.ts`).
pub fn redact_str(input: &str) -> String {
    let re = patterns();

    let step1 = re.private_key.replace_all(input, "[REDACTED PRIVATE KEY]");
    let step2 = re.api_prefix.replace_all(&step1, "[REDACTED]");
    let step3 = re.bearer.replace_all(&step2, "Bearer [REDACTED]");
    let step4 = re.header.replace_all(&step3, "${1}[REDACTED]");
    let step5 = re.assignment.replace_all(&step4, "${1}[REDACTED]");

    step5.into_owned()
}

/// Recursively redact secret keys and strings in a JSON value.
pub fn redact_secrets(value: &Value) -> Value {
    let re = patterns();

    match value {
        Value::String(text) => Value::String(redact_str(text)),
        Value::Array(items) => Value::Array(items.iter().map(redact_secrets).collect()),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (key, item) in map {
                let next = if re.sensitive_key.is_match(key) {
                    Value::String("[REDACTED]".to_owned())
                } else {
                    redact_secrets(item)
                };
                out.insert(key.clone(), next);
            }

            Value::Object(out)
        }
        other => other.clone(),
    }
}
