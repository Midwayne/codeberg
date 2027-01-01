//! Child-process RPC multiplexing loop for `run_script`.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

use super::output::{OutputSink, SinkResult};
use super::protocol::{encode_reply, parse_request, ScriptDispatcher};
use super::spawn::{kill_tree, spawn_python, ScriptProcessError};

/// Parameters controlling a single Python script invocation.
pub struct PythonRun {
    pub python: String,
    pub script_path: PathBuf,
    pub tool_names: Vec<String>,
    pub workdir: PathBuf,
    pub timeout: Option<Duration>,
    pub cancel: CancellationToken,
    pub dispatcher: Arc<ScriptDispatcher>,
    pub sink: OutputSink,
}

/// Final exit metadata and captured output from a completed Python script run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PythonResult {
    pub exit_code: Option<i32>,
    pub output: SinkResult,
    pub timed_out: bool,
}

/// Spawns Python with the embedded prelude, serves tool RPCs, and reaps the child cleanly.
pub async fn run_python(run: PythonRun) -> Result<PythonResult, ScriptProcessError> {
    if run.cancel.is_cancelled() {
        return Err(ScriptProcessError::Cancelled);
    }

    let mut child = spawn_python(&run.python, &run.script_path, &run.tool_names, &run.workdir)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing python stdout pipe"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("missing python stderr pipe"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing python stdin pipe"))?;

    let (reply_tx, mut reply_rx) = mpsc::channel::<String>(64);
    let writer = tokio::spawn(async move {
        let mut stdin = stdin;

        while let Some(line) = reply_rx.recv().await {
            if stdin.write_all(line.as_bytes()).await.is_err() {
                break;
            }
            if stdin.flush().await.is_err() {
                break;
            }
        }
    });

    let sink = Arc::new(Mutex::new(Some(run.sink)));
    let stdout_task = spawn_stdout_pump(
        stdout,
        Arc::clone(&run.dispatcher),
        reply_tx,
        Arc::clone(&sink),
    );
    let stderr_task = spawn_stderr_pump(stderr, Arc::clone(&sink));

    let pid = child.id();
    let (status, timed_out, cancelled) = await_child(child, pid, run.timeout, &run.cancel).await?;

    let _ = stdout_task.await;
    let _ = stderr_task.await;
    writer.abort();
    let _ = writer.await;

    if cancelled {
        return Err(ScriptProcessError::Cancelled);
    }

    let finished_sink = sink
        .lock()
        .await
        .take()
        .ok_or_else(|| io::Error::other("output sink already consumed"))?;
    let output = finished_sink.close().await?;

    Ok(PythonResult {
        exit_code: status.and_then(|s| s.code()),
        output,
        timed_out,
    })
}

fn spawn_stdout_pump(
    stdout: tokio::process::ChildStdout,
    dispatcher: Arc<ScriptDispatcher>,
    reply_tx: mpsc::Sender<String>,
    sink: Arc<Mutex<Option<OutputSink>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();

        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(request) = parse_request(&line) {
                let dispatcher = Arc::clone(&dispatcher);
                let reply_tx = reply_tx.clone();

                tokio::spawn(async move {
                    let reply = dispatcher.dispatch(request).await;
                    let _ = reply_tx.send(encode_reply(&reply)).await;
                });
                continue;
            }

            if let Some(guard) = sink.lock().await.as_mut() {
                let _ = guard.push(&format!("{line}\n")).await;
            }
        }
    })
}

fn spawn_stderr_pump(
    stderr: tokio::process::ChildStderr,
    sink: Arc<Mutex<Option<OutputSink>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = stderr;
        let mut buf = [0u8; 8192];

        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = String::from_utf8_lossy(&buf[..n]);
                    if let Some(guard) = sink.lock().await.as_mut() {
                        let _ = guard.push(&chunk).await;
                    }
                }
            }
        }
    })
}

async fn await_child(
    mut child: Child,
    pid: Option<u32>,
    timeout: Option<Duration>,
    cancel: &CancellationToken,
) -> io::Result<(Option<std::process::ExitStatus>, bool, bool)> {
    let sleep = async {
        match timeout {
            Some(limit) => tokio::time::sleep(limit).await,
            None => std::future::pending::<()>().await,
        }
    };

    tokio::select! {
        status = child.wait() => Ok((Some(status?), false, false)),
        _ = sleep => {
            kill_tree(&mut child, pid).await;
            let status = child.wait().await.ok();
            Ok((status, true, false))
        }
        _ = cancel.cancelled() => {
            kill_tree(&mut child, pid).await;
            let status = child.wait().await.ok();
            Ok((status, false, true))
        }
    }
}
