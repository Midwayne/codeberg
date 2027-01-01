//! Managed Browser Use child-process handle communicating over stdio JSONL.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::config::{worker_environment, BrowserConfig};
use super::error::BrowserError;
use super::process_io::{build_command, read_one_line, signal_group};
use super::protocol::{parse_worker_result, WorkerResult};

const GRACEFUL_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

struct WorkerIo {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    pid: Option<u32>,
    buffer: Vec<u8>,
    closed: bool,
}

/// One on-demand Python browser-use worker retaining browser state across JSONL turns.
pub(crate) struct BrowserWorker {
    provider: String,
    model: String,
    headless: bool,
    busy: AtomicBool,
    io: Mutex<WorkerIo>,
}

impl BrowserWorker {
    pub(crate) fn spawn(config: &BrowserConfig, cwd: &Path) -> Result<Self, BrowserError> {
        let mut cmd = build_command(config);
        cmd.current_dir(cwd)
            .env_clear()
            .envs(worker_environment(&config.env, &config.provider))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd
            .spawn()
            .map_err(|err| BrowserError::SpawnFailed(err.to_string()))?;
        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();

        Ok(Self {
            provider: config.provider.clone(),
            model: config.model.clone(),
            headless: config.headless,
            busy: AtomicBool::new(false),
            io: Mutex::new(WorkerIo {
                child,
                stdin,
                stdout,
                pid,
                buffer: Vec::new(),
                closed: false,
            }),
        })
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub(crate) async fn run_task(
        &self,
        task: &str,
        keep_open: bool,
        vision: bool,
        cancel: &CancellationToken,
    ) -> Result<WorkerResult, BrowserError> {
        if cancel.is_cancelled() {
            return Err(BrowserError::Cancelled);
        }

        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(BrowserError::SessionBusy);
        }

        let outcome = self.execute_locked(task, keep_open, vision, cancel).await;
        self.busy.store(false, Ordering::Release);

        outcome
    }

    pub(crate) async fn close(&self) {
        let mut io = self.io.lock().await;

        if io.closed {
            return;
        }

        io.closed = true;

        if let Some(mut stdin) = io.stdin.take() {
            let _ = stdin.write_all(b"{\"close\":true}\n").await;
            let _ = stdin.flush().await;
            drop(stdin);
        }

        let pid = io.pid;
        let exited = tokio::time::timeout(GRACEFUL_CLOSE_TIMEOUT, io.child.wait()).await;

        if exited.is_err() {
            signal_group(&mut io.child, pid, true).await;
            let _ = io.child.wait().await;
        }
    }

    async fn execute_locked(
        &self,
        task: &str,
        keep_open: bool,
        vision: bool,
        cancel: &CancellationToken,
    ) -> Result<WorkerResult, BrowserError> {
        let mut io = self.io.lock().await;

        if io.closed {
            return Err(BrowserError::SessionUnavailable);
        }

        let payload = json!({
            "task": task,
            "keepOpen": keep_open,
            "vision": vision,
            "provider": self.provider,
            "model": self.model,
            "headless": self.headless,
        });
        let encoded = format!("{payload}\n");

        let Some(stdin) = io.stdin.as_mut() else {
            return Err(BrowserError::SessionUnavailable);
        };

        if stdin.write_all(encoded.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            io.closed = true;
            return Err(BrowserError::WorkerExited);
        }

        let mut stdout = match io.stdout.take() {
            Some(s) => s,
            None => return Err(BrowserError::SessionUnavailable),
        };
        let mut buffer = std::mem::take(&mut io.buffer);

        let read_result = tokio::select! {
            _ = cancel.cancelled() => {
                let pid = io.pid;
                io.closed = true;
                io.stdin.take();
                signal_group(&mut io.child, pid, false).await;
                let exited = tokio::time::timeout(Duration::from_millis(500), io.child.wait()).await;
                if exited.is_err() {
                    signal_group(&mut io.child, pid, true).await;
                    let _ = io.child.wait().await;
                }
                return Err(BrowserError::Cancelled);
            }
            res = read_one_line(&mut stdout, &mut buffer) => res,
        };

        io.stdout = Some(stdout);
        io.buffer = buffer;

        match read_result {
            Ok(line) => parse_worker_result(&line),
            Err(err) => {
                io.closed = true;
                let pid = io.pid;
                signal_group(&mut io.child, pid, true).await;
                let _ = io.child.wait().await;
                Err(err)
            }
        }
    }
}
