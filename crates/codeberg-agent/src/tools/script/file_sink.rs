//! Streaming file sink writing script output under `<context>/scripts/`.

use std::io;
use std::path::PathBuf;

use chrono::Utc;
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use super::output::SinkResult;
use crate::context::{safe_cut_utf8, safe_start_utf8, ContextStore};

const PREVIEW_HEAD_CHARS: usize = 1_000;
const PREVIEW_TAIL_CHARS: usize = 2_000;

/// Streams script output to `<context>/scripts/run_script-<stamp>-<id>.txt`.
pub struct FileSink {
    path: PathBuf,
    file: File,
    head: String,
    tail: String,
    chars: usize,
    bytes: u64,
}

impl FileSink {
    /// Creates a uniquely named output file under `<context>/scripts/`.
    pub async fn create(store: &ContextStore) -> io::Result<Self> {
        let dir = store.root().join("scripts");
        fs::create_dir_all(&dir).await?;

        let stamp = Utc::now().format("%Y-%m-%dT%H-%M-%S-%3fZ");
        let short_id = &Uuid::new_v4().simple().to_string()[..8];
        let path = dir.join(format!("run_script-{stamp}-{short_id}.txt"));

        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await?;

        Ok(Self {
            path,
            file,
            head: String::new(),
            tail: String::new(),
            chars: 0,
            bytes: 0,
        })
    }

    /// Streams `chunk` to disk and updates bounded UTF-8 head/tail previews.
    pub async fn push(&mut self, chunk: &str) -> io::Result<()> {
        let chunk_chars = chunk.chars().count();
        self.chars += chunk_chars;
        self.bytes += chunk.len() as u64;

        let head_len = self.head.chars().count();
        if head_len < PREVIEW_HEAD_CHARS {
            let take = PREVIEW_HEAD_CHARS - head_len;
            let end = safe_cut_utf8(chunk, take);
            self.head.push_str(&chunk[..end]);
        }

        self.tail.push_str(chunk);
        let tail_len = self.tail.chars().count();
        if tail_len > PREVIEW_TAIL_CHARS {
            let start = safe_start_utf8(&self.tail, tail_len - PREVIEW_TAIL_CHARS);
            self.tail.drain(..start);
        }

        self.file.write_all(chunk.as_bytes()).await
    }

    /// Flushes the file handle and returns file metadata and preview.
    pub async fn close(mut self) -> io::Result<SinkResult> {
        self.file.flush().await?;
        let preview = self.preview();

        Ok(SinkResult::File {
            path: self.path,
            bytes: self.bytes,
            preview,
        })
    }

    fn preview(&self) -> String {
        if self.chars <= PREVIEW_HEAD_CHARS {
            return self.head.clone();
        }

        let head_len = self.head.chars().count();
        let rest = self.chars.saturating_sub(head_len);

        if rest <= PREVIEW_TAIL_CHARS {
            let tail_len = self.tail.chars().count();
            let start = safe_start_utf8(&self.tail, tail_len.saturating_sub(rest));
            return format!("{}{}", self.head, &self.tail[start..]);
        }

        let omitted = rest - PREVIEW_TAIL_CHARS;

        format!(
            "{}\n… [{omitted} chars omitted; the full output is in the file] …\n{}",
            self.head, self.tail
        )
    }
}
