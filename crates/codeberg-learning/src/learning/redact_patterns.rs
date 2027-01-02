//! Token, Bearer, and key-value credential pattern scanners used by `redact.rs`.

pub(super) fn redact_prefixed_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let at_boundary = i == 0 || !is_word_byte(bytes[i - 1]);

        if at_boundary {
            if let Some(end) = match_prefixed_token(input, i) {
                out.push_str("[REDACTED]");
                i = end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn match_prefixed_token(input: &str, start: usize) -> Option<usize> {
    let slice = &input[start..];

    for prefix in ["sk-ant-", "sk-", "rk-", "pk-"] {
        if let Some(after) = slice.strip_prefix(prefix) {
            let len = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .count();

            if len >= 12 {
                return Some(start + prefix.len() + len);
            }
        }
    }

    None
}

pub(super) fn redact_bearer_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let lower = input.to_ascii_lowercase();
    let mut i = 0;

    while i < input.len() {
        let at_boundary = i == 0 || !is_word_byte(input.as_bytes()[i - 1]);

        let is_bearer = at_boundary
            && lower[i..].starts_with("bearer")
            && input
                .as_bytes()
                .get(i + 6)
                .is_some_and(|b| matches!(*b, b' ' | b'\t'));

        if is_bearer {
            let after_word = i + 6;
            let ws_len = input[after_word..]
                .bytes()
                .take_while(|b| matches!(*b, b' ' | b'\t'))
                .count();
            let tok_start = after_word + ws_len;
            let tok_len = input[tok_start..]
                .bytes()
                .take_while(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'-' | b'=')
                })
                .count();

            if tok_len > 0 {
                out.push_str(&input[i..tok_start]);
                out.push_str("[REDACTED]");
                i = tok_start + tok_len;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

pub(super) fn redact_kv_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < input.len() {
        let at_boundary = i == 0 || !is_word_byte(input.as_bytes()[i - 1]);

        if at_boundary {
            if let Some((key_end, val_end)) = match_kv_secret(input, i) {
                out.push_str(&input[i..key_end]);
                out.push_str("[REDACTED]");
                i = val_end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn match_kv_secret(input: &str, start: usize) -> Option<(usize, usize)> {
    let slice = &input[start..];
    let key_len = slice
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .count();

    if key_len == 0 {
        return None;
    }

    let key_lower = slice[..key_len].to_ascii_lowercase();
    let is_secret = [
        "api_key",
        "api-key",
        "apikey",
        "token",
        "password",
        "secret",
        "private_key",
        "credential",
    ]
    .iter()
    .any(|needle| key_lower.ends_with(needle));

    if !is_secret {
        return None;
    }

    let mut pos = start + key_len;
    pos += input[pos..]
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();

    let sep = input.as_bytes().get(pos)?;

    if !matches!(sep, b':' | b'=') {
        return None;
    }

    pos += 1;
    pos += input[pos..]
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();

    let val_len = input[pos..]
        .bytes()
        .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b',' | b';'))
        .count();

    if val_len == 0 {
        return None;
    }

    Some((pos, pos + val_len))
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
