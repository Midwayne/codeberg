//! Server-Sent Events (SSE) formatting helpers for UI Message Stream v1.

use super::chunk::UiStreamChunk;
use crate::AgentError;

/// Terminal SSE marker ending a UI Message Stream v1 response.
pub const SSE_DONE: &str = "data: [DONE]\n\n";

/// Required `content-type` header for SSE responses.
pub const SSE_CONTENT_TYPE: &str = "text/event-stream";

/// Protocol version header expected by the browser chat client.
pub const SSE_STREAM_HEADER: (&str, &str) = ("x-vercel-ai-ui-message-stream", "v1");

/// Format a single chunk as an SSE `data:` frame (`data: {...}\n\n`).
pub fn format_sse_chunk(chunk: &UiStreamChunk) -> Result<String, AgentError> {
    let json = serde_json::to_string(chunk)
        .map_err(|err| AgentError::InvalidStreamChunk(err.to_string()))?;

    Ok(format!("data: {json}\n\n"))
}

/// Return the terminal SSE `[DONE]` frame.
pub fn format_sse_done() -> &'static str {
    SSE_DONE
}

/// Encode a slice of chunks into an SSE body, optionally appending `data: [DONE]\n\n`.
pub fn encode_sse_events(
    chunks: &[UiStreamChunk],
    include_done: bool,
) -> Result<String, AgentError> {
    let mut body = String::new();

    for chunk in chunks {
        body.push_str(&format_sse_chunk(chunk)?);
    }

    if include_done {
        body.push_str(SSE_DONE);
    }

    Ok(body)
}

/// Parse one raw SSE line into a `UiStreamChunk`.
///
/// Returns `Ok(None)` for empty lines, comment lines (`:`), and `data: [DONE]`.
pub fn parse_sse_data_line(line: &str) -> Result<Option<UiStreamChunk>, AgentError> {
    let trimmed = line.trim_end_matches(['\r', '\n']);

    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(None);
    }

    let payload = trimmed
        .strip_prefix("data: ")
        .or_else(|| trimmed.strip_prefix("data:"))
        .ok_or_else(|| AgentError::InvalidStreamChunk(format!("unexpected SSE line: {trimmed}")))?;

    if payload.trim() == "[DONE]" {
        return Ok(None);
    }

    let chunk = serde_json::from_str::<UiStreamChunk>(payload)
        .map_err(|err| AgentError::InvalidStreamChunk(err.to_string()))?;

    Ok(Some(chunk))
}
