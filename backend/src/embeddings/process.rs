//! Binary protocol shared with scripts/embedding_worker.py.

use super::{config, deadline, runtime::Task, WorkerConfig};
use std::{
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    process::{ChildStdin, ChildStdout, Command, Stdio},
};

pub(super) struct Process {
    // Each text is two writes; buffer them into one pipe write per request.
    input: BufWriter<ChildStdin>,
    deadline: deadline::Deadline,
    output: BufReader<ChildStdout>,
    pub(super) dim: usize,
    task_protocol: bool,
}

impl Process {
    pub(super) fn start(config: &WorkerConfig) -> io::Result<Self> {
        let timeout = config::request_timeout()?;
        let mut child = deadline::spawn(
            Command::new(&config.python)
                .args([&config.script, &config.backend, &config.model])
                .env("CBERG_EMBED_BACKEND", &config.backend)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )?;

        let output = BufReader::new(child.stdout.take().unwrap());
        let mut worker = Self {
            input: BufWriter::new(child.stdin.take().unwrap()),
            deadline: deadline::Deadline::start(child, timeout)?,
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

    pub(super) fn batch(&mut self, texts: &[&str], task: Task) -> io::Result<Vec<Vec<f32>>> {
        self.deadline.active(true)?;
        self.write_request(texts, task)?;
        let rows = self.read_rows(texts.len())?;
        self.deadline.active(false)?;

        Ok(rows)
    }

    fn write_request(&mut self, texts: &[&str], task: Task) -> io::Result<()> {
        let mut count = u32::try_from(texts.len()).map_err(io::Error::other)?;

        // Task-aware workers reserve the high bit for query embeddings.
        if task == Task::Query && self.task_protocol {
            count |= 1 << 31;
        }

        self.input.write_all(&count.to_ne_bytes())?;

        for text in texts {
            let len = u32::try_from(text.len()).map_err(io::Error::other)?;
            self.input.write_all(&len.to_ne_bytes())?;
            self.input.write_all(text.as_bytes())?;
        }

        self.input.flush()
    }

    fn read_rows(&mut self, count: usize) -> io::Result<Vec<Vec<f32>>> {
        let mut rows = Vec::with_capacity(count);
        let mut buffer = vec![0; self.dim * 4];

        for _ in 0..count {
            self.output.read_exact(&mut buffer)?;

            let (values, _) = buffer.as_chunks::<4>();
            rows.push(values.iter().copied().map(f32::from_ne_bytes).collect());
        }

        Ok(rows)
    }
}
