//! Bounded text-segment reader rejecting binary or oversized files.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use super::limits::{safe_cut_utf8, MAX_FILE_BYTES, MAX_SEGMENT_CHARS};
use super::store::ContextError;

/// One bounded segment of a line (1-based line and char column).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TextSegment {
    pub line: usize,
    pub column: usize,
    pub text: String,
    pub end: bool,
}

/// Read a validated text file into bounded line segments.
///
/// Rejects non-files, files larger than `MAX_FILE_BYTES`, invalid UTF-8, and binary files
/// containing NUL bytes.
pub(super) fn read_segments(file: &Path) -> Result<Vec<TextSegment>, ContextError> {
    let meta = fs::metadata(file)?;

    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(ContextError::Unreadable(file.display().to_string()));
    }

    let mut handle = File::open(file)?;
    let mut bytes = Vec::with_capacity(meta.len().min(64 * 1024) as usize);
    handle.read_to_end(&mut bytes)?;

    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err(ContextError::Unreadable(file.display().to_string()));
    }

    let content = std::str::from_utf8(&bytes)
        .map_err(|_| ContextError::Unreadable(file.display().to_string()))?;

    Ok(split_into_segments(content))
}

fn split_into_segments(content: &str) -> Vec<TextSegment> {
    let mut segments = Vec::new();

    for (line, raw_line) in (1usize..).zip(content.split('\n')) {
        let stripped = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut column = 1usize;
        let mut rest = stripped;

        loop {
            let cut = safe_cut_utf8(rest, MAX_SEGMENT_CHARS);
            let is_end = cut == rest.len();
            let piece = &rest[..cut];

            segments.push(TextSegment {
                line,
                column,
                text: piece.to_owned(),
                end: is_end,
            });

            if is_end {
                break;
            }

            column += piece.chars().count();
            rest = &rest[cut..];
        }
    }

    segments
}
