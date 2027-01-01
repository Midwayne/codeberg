//! Size bounds, UTF-8-safe slicing, and naming helpers for dynamic context files.

use sha2::{Digest, Sha256};

/// Maximum file size eligible for `context_read`, `context_grep`, or `context_tail` (50 MiB).
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// Maximum characters returned from one context tool invocation.
pub const MAX_CONTEXT_CHARS: usize = 8_000;

/// Maximum characters kept in a single streamed line segment.
pub const MAX_SEGMENT_CHARS: usize = 2_000;

/// Maximum lines returned by `context_read`.
pub const MAX_READ_LINES: usize = 400;

/// Maximum lines returned by `context_tail`.
pub const MAX_TAIL_LINES: usize = 400;

/// Maximum files walked during a single `context_grep`.
pub const MAX_GREP_FILES: usize = 2_000;

/// Maximum directory nesting depth walked during `context_grep`.
pub const MAX_WALK_DEPTH: usize = 8;

/// Maximum pattern length accepted by `context_grep`.
pub const MAX_GREP_PATTERN: usize = 16_384;

/// Maximum nested capture/non-capture group depth accepted in regex patterns.
pub const MAX_REGEX_GROUP_DEPTH: usize = 32;

/// Tool results longer than this character count are spilled to `.context/tools/`.
pub const SPILL_CHARS: usize = 12_000;

/// Leading characters kept inline inside a spill preview.
pub const SPILL_HEAD_CHARS: usize = 2_000;

/// Trailing characters kept inline inside a spill preview.
pub const SPILL_TAIL_CHARS: usize = 1_500;

/// Clamp an optional integer parameter into `[1, max]`, falling back to `fallback`.
pub fn clamp_int(value: Option<i64>, fallback: usize, max: usize) -> usize {
    let raw = value.unwrap_or(fallback as i64);

    if raw < 1 {
        return 1;
    }

    (raw as usize).min(max)
}

/// Return the largest UTF-8 byte offset `<= byte_limit` that stays on a char boundary.
pub fn safe_cut_utf8(text: &str, max_chars: usize) -> usize {
    text.char_indices()
        .nth(max_chars)
        .map_or(text.len(), |(idx, _)| idx)
}

/// Return the byte offset starting at character index `from_chars` (clamped to `text.len()`).
pub fn safe_start_utf8(text: &str, from_chars: usize) -> usize {
    text.char_indices()
        .nth(from_chars)
        .map_or(text.len(), |(idx, _)| idx)
}

/// Sanitize a single filename or directory segment matching `agent/src/core/context/store.ts`.
pub fn safe_segment(name: &str) -> String {
    let mut cleaned = String::with_capacity(name.len().min(80));
    let mut last_underscore = false;

    for ch in name.chars() {
        let allowed = ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-');

        if allowed {
            cleaned.push(ch);
            last_underscore = false;
        } else if !last_underscore {
            cleaned.push('_');
            last_underscore = true;
        }
    }

    let trimmed = cleaned.trim_matches('_');
    let truncated: String = trimmed.chars().take(80).collect();

    if truncated.is_empty() {
        "item".to_owned()
    } else {
        truncated
    }
}

/// Return the first 16 hex characters of the SHA-256 digest of `body`.
pub fn content_hash(body: &str) -> String {
    let digest = Sha256::digest(body.as_bytes());
    let full = hex::encode(digest);

    full[..16].to_owned()
}
