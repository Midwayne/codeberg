//! Output sinks for `run_script`: sink enum and bounded in-memory capture.

use std::io;
use std::path::PathBuf;

use super::file_sink::FileSink;

/// Maximum bytes retained in memory when `output_to_file` is false (50 MiB).
pub const MAX_INLINE_CAPTURE_BYTES: usize = 50 * 1024 * 1024;

/// Collected script output returned when the Python process exits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinkResult {
    Inline {
        output: String,
    },
    File {
        path: PathBuf,
        bytes: u64,
        preview: String,
    },
}

/// Destination receiving stdout fallback lines and stderr chunks while a script runs.
pub enum OutputSink {
    Memory(MemorySink),
    File(FileSink),
}

impl OutputSink {
    /// Appends a UTF-8 text chunk to the underlying sink.
    pub async fn push(&mut self, chunk: &str) -> io::Result<()> {
        match self {
            Self::Memory(sink) => {
                sink.push(chunk);
                Ok(())
            }
            Self::File(sink) => sink.push(chunk).await,
        }
    }

    /// Flushes and finalizes the sink into a [`SinkResult`].
    pub async fn close(self) -> io::Result<SinkResult> {
        match self {
            Self::Memory(sink) => Ok(sink.close()),
            Self::File(sink) => sink.close().await,
        }
    }
}

/// Collects printed script output in memory with a hard safety byte cap.
#[derive(Debug, Default)]
pub struct MemorySink {
    buffer: String,
    truncated: bool,
}

impl MemorySink {
    /// Creates an empty in-memory sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `chunk`, capping total captured bytes at [`MAX_INLINE_CAPTURE_BYTES`].
    pub fn push(&mut self, chunk: &str) {
        if self.buffer.len() >= MAX_INLINE_CAPTURE_BYTES {
            self.truncated = true;
            return;
        }

        let remaining = MAX_INLINE_CAPTURE_BYTES - self.buffer.len();

        if chunk.len() <= remaining {
            self.buffer.push_str(chunk);
            return;
        }

        let cut = safe_cut_bytes(chunk, remaining);
        self.buffer.push_str(&chunk[..cut]);
        self.truncated = true;
    }

    /// Finalizes captured output.
    pub fn close(mut self) -> SinkResult {
        if self.truncated {
            self.buffer
                .push_str("\n[output truncated at 50 MiB capture limit]");
        }

        SinkResult::Inline {
            output: self.buffer,
        }
    }
}

fn safe_cut_bytes(text: &str, max_bytes: usize) -> usize {
    let mut end = max_bytes.min(text.len());

    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }

    end
}
