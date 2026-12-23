//! Binary protocol shared with scripts/embedding_worker.py.
use super::{deadline, WorkerConfig};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{ChildStdin, ChildStdout, Command, Stdio},
};

pub(super) struct Process {
    input: ChildStdin,
    deadline: deadline::Deadline,
    output: BufReader<ChildStdout>,
    pub(super) dim: usize,
    task_protocol: bool,
}

impl Process {
    pub(super) fn start(config: WorkerConfig) -> io::Result<Self> {
        let timeout = std::env::var("CBERG_EMBED_TIMEOUT_MS")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or(Ok(300_000), |s| s.parse::<u64>())
            .map_err(io::Error::other)?;
        if !(1..=3_600_000).contains(&timeout) {
            return Err(io::Error::other("invalid CBERG_EMBED_TIMEOUT_MS"));
        }
        let mut child = deadline::spawn(
            Command::new(config.python)
                .args([config.script, config.backend.clone(), config.model])
                .env("CBERG_EMBED_BACKEND", &config.backend)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )?;
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut worker = Self {
            input: child.stdin.take().unwrap(),
            deadline: deadline::Deadline::start(child, std::time::Duration::from_millis(timeout))?,
            output,
            dim: 0,

            task_protocol: matches!(
                config.backend.as_str(),
                "gemma-mlx" | "sentence-transformers"
            ),
        };
        let mut header = String::new();
        worker.output.by_ref().take(64).read_line(&mut header)?;
        worker.dim = header
            .trim()
            .strip_prefix("READY ")
            .and_then(|s| s.parse().ok())
            .filter(|v| (1..=16384).contains(v))
            .ok_or(io::ErrorKind::InvalidData)?;
        worker.deadline.active(false)?;
        Ok(worker)
    }
    pub(super) fn batch(&mut self, texts: &[&str], query: bool) -> io::Result<Vec<Vec<f32>>> {
        let count = texts.len() as u32
            | if query && self.task_protocol {
                1 << 31
            } else {
                0
            };
        self.deadline.active(true)?;
        let stdin = &mut self.input;
        stdin.write_all(&count.to_ne_bytes())?;
        for text in texts {
            let len = u32::try_from(text.len()).map_err(io::Error::other)?;
            stdin.write_all(&len.to_ne_bytes())?;
            stdin.write_all(text.as_bytes())?;
        }
        stdin.flush()?;
        let mut rows = Vec::with_capacity(texts.len());
        let mut buffer = vec![0; self.dim * 4];
        for _ in texts {
            self.output.read_exact(&mut buffer)?;
            rows.push(
                buffer
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| f32::from_ne_bytes(*v))
                    .collect(),
            );
        }
        self.deadline.active(false)?;
        Ok(rows)
    }
}
