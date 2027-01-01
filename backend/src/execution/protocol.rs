//! Versioned newline-delimited JSON protocol for the Node execution worker.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};
use tokio::time::timeout;

pub use super::sanitize::sanitize_error_text;
use super::{ExecutionError, RejectCode, TurnRequest, TurnStatus};

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub enum WireCommand {
    Start { id: u64, request: Box<TurnRequest> },
    Cancel { id: u64 },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WireReply {
    Ready,
    Shutdown,
    Event {
        id: u64,
        data: Value,
    },
    Tool {
        id: u64,
        data: Value,
    },
    Usage {
        id: u64,
        data: Value,
    },
    Rejected {
        id: u64,
        code: RejectCode,
    },
    End {
        id: u64,
        status: TurnStatus,
        error: Option<String>,
    },
}

#[derive(Serialize)]
struct OutboundStart<'a> {
    version: u32,
    op: &'static str,
    id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: &'a Option<String>,
    #[serde(rename = "projectId", skip_serializing_if = "Option::is_none")]
    project_id: &'a Option<String>,
    #[serde(rename = "chatId", skip_serializing_if = "Option::is_none")]
    chat_id: &'a Option<String>,
    #[serde(rename = "runId", skip_serializing_if = "Option::is_none")]
    run_id: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    messages: &'a Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selection: &'a Option<Value>,
    #[serde(rename = "daemonUrl", skip_serializing_if = "Option::is_none")]
    daemon_url: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    home: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: &'a Option<Value>,
}

#[derive(Serialize)]
struct OutboundControl {
    version: u32,
    op: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
}

#[derive(Deserialize)]
struct RawReply {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
    id: Option<u64>,
    data: Option<Value>,
    code: Option<String>,
    status: Option<String>,
    error: Option<String>,
}

/// Serializes one command as a bounded newline-terminated UTF-8 JSON frame.
pub fn encode_frame(command: &WireCommand, max_bytes: usize) -> Result<Vec<u8>, ExecutionError> {
    let mut bytes = match command {
        WireCommand::Start { id, request } => {
            if *id == 0 {
                return Err(ExecutionError::InvalidFrame);
            }

            serde_json::to_vec(&OutboundStart {
                version: PROTOCOL_VERSION,
                op: "start",
                id: *id,
                prompt: &request.prompt,
                project_id: &request.project_id,
                chat_id: &request.chat_id,
                run_id: &request.run_id,
                messages: &request.messages,
                selection: &request.selection,
                daemon_url: &request.daemon_url,
                home: &request.home,
                task: &request.task,
            })
            .map_err(|_| ExecutionError::InvalidFrame)?
        }
        WireCommand::Cancel { id } => {
            if *id == 0 {
                return Err(ExecutionError::InvalidFrame);
            }

            serde_json::to_vec(&OutboundControl {
                version: PROTOCOL_VERSION,
                op: "cancel",
                id: Some(*id),
            })
            .map_err(|_| ExecutionError::InvalidFrame)?
        }
        WireCommand::Shutdown => serde_json::to_vec(&OutboundControl {
            version: PROTOCOL_VERSION,
            op: "shutdown",
            id: None,
        })
        .map_err(|_| ExecutionError::InvalidFrame)?,
    };

    if bytes.len() > max_bytes {
        return Err(ExecutionError::FrameTooLarge);
    }

    bytes.push(b'\n');
    Ok(bytes)
}

/// Reads and validates one bounded JSON frame. Returns `Ok(None)` on clean EOF.
pub async fn read_frame<R: AsyncBufRead + Unpin>(
    input: &mut R,
    max_bytes: usize,
) -> Result<Option<WireReply>, ExecutionError> {
    let mut line = Vec::new();
    let limit = max_bytes.saturating_add(1) as u64;
    let read = input.take(limit).read_until(b'\n', &mut line).await?;

    if read == 0 {
        return Ok(None);
    }

    if line.last() != Some(&b'\n') {
        return Err(if line.len() > max_bytes {
            ExecutionError::FrameTooLarge
        } else {
            ExecutionError::InvalidFrame
        });
    }

    line.pop();

    if line.len() > max_bytes {
        return Err(ExecutionError::FrameTooLarge);
    }

    parse_reply(&line).map(Some)
}

/// Waits for the initial v1 `ready` frame within `deadline`.
pub async fn read_ready<R: AsyncBufRead + Unpin>(
    input: &mut R,
    max_bytes: usize,
    deadline: Duration,
) -> Result<(), ExecutionError> {
    let reply = timeout(deadline, read_frame(input, max_bytes))
        .await
        .map_err(|_| ExecutionError::StartupTimeout)??;

    match reply {
        Some(WireReply::Ready) => Ok(()),
        Some(_) | None => Err(ExecutionError::InvalidFrame),
    }
}

fn parse_reply(bytes: &[u8]) -> Result<WireReply, ExecutionError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ExecutionError::InvalidFrame)?;
    let raw: RawReply = serde_json::from_str(text).map_err(|_| ExecutionError::InvalidFrame)?;

    if raw.version != PROTOCOL_VERSION {
        return Err(ExecutionError::InvalidFrame);
    }

    let id = || match raw.id {
        Some(value) if value > 0 => Ok(value),
        _ => Err(ExecutionError::InvalidFrame),
    };

    match raw.kind.as_str() {
        "ready" => Ok(WireReply::Ready),
        "shutdown" => Ok(WireReply::Shutdown),
        "event" => Ok(WireReply::Event {
            id: id()?,
            data: raw.data.ok_or(ExecutionError::InvalidFrame)?,
        }),
        "tool" => Ok(WireReply::Tool {
            id: id()?,
            data: raw.data.ok_or(ExecutionError::InvalidFrame)?,
        }),
        "usage" => Ok(WireReply::Usage {
            id: id()?,
            data: raw.data.ok_or(ExecutionError::InvalidFrame)?,
        }),
        "rejected" => Ok(WireReply::Rejected {
            id: id()?,
            code: match raw.code.as_deref() {
                Some("busy") => RejectCode::Busy,
                Some("stale_id") => RejectCode::StaleId,
                Some("closed") => RejectCode::Closed,
                _ => return Err(ExecutionError::InvalidFrame),
            },
        }),
        "end" => Ok(WireReply::End {
            id: id()?,
            status: match raw.status.as_deref() {
                Some("completed") => TurnStatus::Completed,
                Some("cancelled") => TurnStatus::Cancelled,
                Some("failed") => TurnStatus::Failed,
                _ => return Err(ExecutionError::InvalidFrame),
            },
            error: raw.error.map(|value| sanitize_error_text(&value)),
        }),
        _ => Err(ExecutionError::InvalidFrame),
    }
}
