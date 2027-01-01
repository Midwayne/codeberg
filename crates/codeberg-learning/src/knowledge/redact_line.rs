//! Line-level secret header, key-value assignment, and token redaction helpers.

const HEADER_PREFIXES: [&str; 4] = [
    "proxy-authorization:",
    "authorization:",
    "x-api-key:",
    "set-cookie:",
];

/// Redacts HTTP secret headers, secret key-value assignments, and known API token shapes.
pub(crate) fn redact_line(line: &str) -> String {
    if let Some((pos, header_len)) = find_earliest_header(line) {
        let redacted_prefix = redact_tokens(&redact_assignments(&line[..pos]));
        let header = &line[pos..pos + header_len];
        return format!("{redacted_prefix}{header} [REDACTED]");
    }

    let with_assignments = redact_assignments(line);
    redact_tokens(&with_assignments)
}

/// Finds the earliest boundary-delimited secret HTTP header prefix in `line`.
pub(crate) fn find_earliest_header(line: &str) -> Option<(usize, usize)> {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut best: Option<(usize, usize)> = None;

    for header in HEADER_PREFIXES {
        let mut search_from = 0usize;

        while let Some(rel) = lower[search_from..].find(header) {
            let pos = search_from + rel;
            let at_boundary = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();

            if at_boundary {
                let is_better = match best {
                    None => true,
                    Some((best_pos, best_len)) => {
                        pos < best_pos || (pos == best_pos && header.len() > best_len)
                    }
                };

                if is_better {
                    best = Some((pos, header.len()));
                }

                break;
            }

            search_from = pos + 1;
        }
    }

    best
}

fn redact_assignments(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut idx = 0usize;

    while idx < bytes.len() {
        if let Some((key_end, val_start, val_end)) = match_secret_assignment(line, idx) {
            out.push_str(&line[idx..val_start]);
            out.push_str("[REDACTED]");
            idx = if val_end > key_end { val_end } else { key_end };
            continue;
        }

        let ch = line[idx..].chars().next().unwrap_or(' ');
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

fn match_secret_assignment(line: &str, start: usize) -> Option<(usize, usize, usize)> {
    if start > 0 && is_ident_byte(line.as_bytes()[start - 1]) {
        return None;
    }

    let bytes = line.as_bytes();
    let mut end = start;

    while end < bytes.len() && is_ident_byte(bytes[end]) {
        end += 1;
    }

    if end == start {
        return None;
    }

    let key = line[start..end].to_ascii_lowercase();
    let matches_key = matches!(
        key.as_str(),
        "api_key" | "api-key" | "apikey" | "token" | "password" | "secret"
    ) || key.contains("api_key")
        || key.contains("token")
        || key.contains("password")
        || key.contains("secret")
        || key.contains("private_key")
        || key.contains("credential");

    if !matches_key {
        return None;
    }

    let mut pos = end;
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }

    if pos >= bytes.len() || (bytes[pos] != b'=' && bytes[pos] != b':') {
        return None;
    }

    pos += 1;
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }

    let val_start = pos;
    while pos < bytes.len() && !matches!(bytes[pos], b' ' | b'\t' | b',' | b';') {
        pos += 1;
    }

    (pos > val_start).then_some((end, val_start, pos))
}

fn redact_tokens(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut idx = 0usize;

    while idx < bytes.len() {
        if let Some((prefix_end, tok_end)) = match_bearer_token(line, idx) {
            out.push_str(&line[idx..prefix_end]);
            out.push_str("[REDACTED]");
            idx = tok_end;
            continue;
        }

        if is_ident_byte(bytes[idx]) {
            let mut end = idx;

            while end < bytes.len() && is_ident_byte(bytes[end]) {
                end += 1;
            }

            let word = &line[idx..end];

            if looks_like_secret_token(word) {
                out.push_str("[REDACTED]");
            } else {
                out.push_str(word);
            }

            idx = end;
            continue;
        }

        let ch = line[idx..].chars().next().unwrap_or(' ');
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

fn match_bearer_token(line: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();

    if start > 0 && is_ident_byte(bytes[start - 1]) {
        return None;
    }

    let rest = &line[start..];

    if rest.len() <= 6 || !rest[..6].eq_ignore_ascii_case("bearer") {
        return None;
    }

    let mut pos = start + 6;
    let ws_start = pos;

    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
        pos += 1;
    }

    if pos == ws_start {
        return None;
    }

    let tok_start = pos;

    while pos < bytes.len() && is_bearer_token_byte(bytes[pos]) {
        pos += 1;
    }

    (pos > tok_start).then_some((tok_start, pos))
}

fn looks_like_secret_token(word: &str) -> bool {
    let trimmed = word.trim_matches(|ch: char| {
        matches!(ch, '"' | '\'' | ',' | ';' | ')' | '(' | '[' | ']' | '.')
    });

    if let Some(rest) = trimmed
        .strip_prefix("sk-")
        .or_else(|| trimmed.strip_prefix("rk-"))
        .or_else(|| trimmed.strip_prefix("pk-"))
    {
        return rest.len() >= 12
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    }

    if let Some(rest) = trimmed.strip_prefix("AIza") {
        return rest.len() >= 16;
    }

    ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
        .iter()
        .any(|prefix| trimmed.strip_prefix(prefix).is_some_and(|r| r.len() >= 16))
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn is_bearer_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'+' | b'/' | b'-' | b'=')
}
