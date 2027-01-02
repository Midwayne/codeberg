//! File reader trait and built-in `ToolFileReader` / `LocalRootFileReader` implementations.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome};

use super::types::DecisionError;

/// Maximum bytes read from a single local file before stopping to avoid OOM on huge files.
const MAX_LOCAL_FILE_READ_BYTES: u64 = 2 * 1024 * 1024;

/// Validated, normalized, and deduplicated file attachment request.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NormalizedDecisionFile {
    pub repo: String,
    pub path: String,
    pub start_line: u64,
    pub end_line: u64,
}

/// Raw file slice returned by a `DecisionFileReader`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFileExcerpt {
    pub content: String,
    pub start_line: u64,
    pub end_line: u64,
    pub total_lines: u64,
}

/// Abstraction decoupling decision evidence reading from `codeberg-d` or local disk.
#[async_trait]
pub trait DecisionFileReader: Send + Sync {
    /// Reads the requested bounded line slice for `file`.
    async fn read_file(
        &self,
        file: &NormalizedDecisionFile,
        cancel: CancellationToken,
    ) -> Result<RawFileExcerpt, DecisionError>;
}

/// `DecisionFileReader` delegating to a registered `read_file` `ToolExecutor`.
pub struct ToolFileReader {
    tool: Arc<dyn ToolExecutor>,
}

impl ToolFileReader {
    /// Wraps a `read_file` executor.
    pub fn new(tool: Arc<dyn ToolExecutor>) -> Self {
        Self { tool }
    }
}

#[async_trait]
impl DecisionFileReader for ToolFileReader {
    async fn read_file(
        &self,
        file: &NormalizedDecisionFile,
        cancel: CancellationToken,
    ) -> Result<RawFileExcerpt, DecisionError> {
        let ctx = ToolCallContext::minimal("decision-file-read", cancel);
        let args = json!({
            "repo": file.repo,
            "path": file.path,
            "start_line": file.start_line,
            "end_line": file.end_line,
        });

        match self.tool.execute(args, &ctx).await {
            ToolOutcome::Ok { output, .. } => {
                let Some(content) = output.get("content").and_then(|v| v.as_str()) else {
                    return Err(read_err(file, "invalid file response"));
                };

                let start_line = output
                    .get("start_line")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(file.start_line);
                let end_line = output
                    .get("end_line")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(file.end_line);
                let total_lines = output
                    .get("total_lines")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(end_line);

                Ok(RawFileExcerpt {
                    content: content.to_owned(),
                    start_line,
                    end_line,
                    total_lines,
                })
            }
            ToolOutcome::Error { code, message } => {
                Err(read_err(file, format!("{code}: {message}")))
            }
        }
    }
}

/// Standalone `DecisionFileReader` anchored at canonical repository root directories.
pub struct LocalRootFileReader {
    roots: BTreeMap<String, PathBuf>,
}

impl LocalRootFileReader {
    /// Creates a reader mapping repository keys to allowed root directories.
    pub fn new(roots: BTreeMap<String, PathBuf>) -> Self {
        Self { roots }
    }
}

#[async_trait]
impl DecisionFileReader for LocalRootFileReader {
    async fn read_file(
        &self,
        file: &NormalizedDecisionFile,
        cancel: CancellationToken,
    ) -> Result<RawFileExcerpt, DecisionError> {
        if cancel.is_cancelled() {
            return Err(DecisionError::Cancelled);
        }

        let Some(root) = self.roots.get(&file.repo) else {
            return Err(read_err(file, "unknown repository key"));
        };

        let real_root = tokio::fs::canonicalize(root)
            .await
            .map_err(|e| read_err(file, e.to_string()))?;
        let candidate = real_root.join(&file.path);
        let real_file = tokio::fs::canonicalize(candidate)
            .await
            .map_err(|e| read_err(file, e.to_string()))?;

        if !real_file.starts_with(&real_root) {
            return Err(read_err(file, "path escapes repository root"));
        }

        read_bounded_lines(&real_file, file, &cancel).await
    }
}

async fn read_bounded_lines(
    path: &std::path::Path,
    file: &NormalizedDecisionFile,
    cancel: &CancellationToken,
) -> Result<RawFileExcerpt, DecisionError> {
    let handle = tokio::fs::File::open(path)
        .await
        .map_err(|e| read_err(file, e.to_string()))?;
    let mut reader = BufReader::new(handle.take(MAX_LOCAL_FILE_READ_BYTES));
    let mut buf = Vec::new();
    let mut collected = Vec::new();
    let mut line_no = 0u64;
    let mut has_more = false;

    loop {
        if cancel.is_cancelled() {
            return Err(DecisionError::Cancelled);
        }

        buf.clear();
        let bytes = reader
            .read_until(b'\n', &mut buf)
            .await
            .map_err(|e| read_err(file, e.to_string()))?;

        if bytes == 0 {
            break;
        }

        line_no += 1;

        if line_no > file.end_line {
            has_more = true;
            break;
        }

        if line_no >= file.start_line {
            if buf.ends_with(b"\n") {
                buf.pop();
            }

            if buf.ends_with(b"\r") {
                buf.pop();
            }

            collected.push(String::from_utf8_lossy(&buf).into_owned());
        }
    }

    let lines_included = collected.len() as u64;
    let end_line = if lines_included == 0 {
        file.start_line.min(line_no)
    } else {
        file.start_line + lines_included - 1
    };
    let total_lines = if has_more {
        line_no.max(end_line + 1)
    } else {
        line_no
    };

    Ok(RawFileExcerpt {
        content: collected.join("\n"),
        start_line: file.start_line,
        end_line,
        total_lines,
    })
}

fn read_err(file: &NormalizedDecisionFile, reason: impl Into<String>) -> DecisionError {
    DecisionError::FileReadFailed {
        repo: file.repo.clone(),
        path: file.path.clone(),
        reason: reason.into(),
    }
}
