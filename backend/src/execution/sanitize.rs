//! Secret redaction and length bounding for execution error text.

use std::sync::OnceLock;

use regex::Regex;

const MAX_ERROR_CHARS: usize = 512;

/// Redacts likely credentials and bounds length for error messages.
pub fn sanitize_error_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "execution failed".to_string();
    }

    let mut text = trimmed.replace(['\r', '\n'], " ");

    for regex in secret_patterns() {
        text = regex.replace_all(&text, "$1[redacted]").into_owned();
    }

    if text.chars().count() > MAX_ERROR_CHARS {
        let shortened: String = text.chars().take(MAX_ERROR_CHARS - 3).collect();
        return format!("{shortened}...");
    }

    text
}

fn secret_patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();

    PATTERNS.get_or_init(|| {
        [
            r"(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]+",
            r"(?i)(Basic\s+)[A-Za-z0-9+/=]+",
            r"()\bsk-(?:ant|proj|live|test)?-[A-Za-z0-9_-]{8,}\b",
            r"()\bsk-[A-Za-z0-9_-]{16,}\b",
            r"()\bAIza[0-9A-Za-z_-]{16,}\b",
            r"()\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{16,}\b",
            r"(?i)((?:api[_-]?key|token|secret|password|authorization)\s*[=:]\s*)[^\s,;'\x22`]+",
        ]
        .into_iter()
        .map(|pattern| Regex::new(pattern).expect("valid secret redaction regex"))
        .collect()
    })
}
