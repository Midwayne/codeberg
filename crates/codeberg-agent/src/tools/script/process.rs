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

const PIPE_DRAIN_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_STDOUT_LINE_BYTES: usize = 4 * 1024 * 1024;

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

    run.dispatcher.cancel();

    if cancelled {
        stdout_task.abort();
        stderr_task.abort();
        let _ = stdout_task.await;
        let _ = stderr_task.await;
    } else {
        join_or_abort(stdout_task, PIPE_DRAIN_TIMEOUT).await;
        join_or_abort(stderr_task, PIPE_DRAIN_TIMEOUT).await;
    }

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

async fn join_or_abort(mut handle: tokio::task::JoinHandle<()>, timeout: Duration) {
    if tokio::time::timeout(timeout, &mut handle).await.is_err() {
        handle.abort();
        let _ = handle.await;
    }
}

fn spawn_stdout_pump(
    stdout: tokio::process::ChildStdout,
    dispatcher: Arc<ScriptDispatcher>,
    reply_tx: mpsc::Sender<String>,
    sink: Arc<Mutex<Option<OutputSink>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);

        while let Ok(Some((line, truncated))) =
            read_bounded_line(&mut reader, MAX_STDOUT_LINE_BYTES).await
        {
            if !truncated {
                if let Some(request) = parse_request(&line) {
                    let dispatcher = Arc::clone(&dispatcher);
                    let reply_tx = reply_tx.clone();

                    tokio::spawn(async move {
                        let reply = dispatcher.dispatch(request).await;
                        let _ = reply_tx.send(encode_reply(&reply)).await;
                    });
                    continue;
                }
            }

            if let Some(guard) = sink.lock().await.as_mut() {
                let _ = guard.push(&format!("{line}\n")).await;
            }
        }
    })
}

async fn read_bounded_line(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    max_bytes: usize,
) -> io::Result<Option<(String, bool)>> {
    let mut line = Vec::new();
    let mut truncated = false;
    let mut saw_any = false;

    loop {
        let available = reader.fill_buf().await?;

        if available.is_empty() {
            break;
        }

        saw_any = true;
        let (consume_len, found_nl) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };

        let payload_len = if found_nl {
            consume_len - 1
        } else {
            consume_len
        };

        if line.len() < max_bytes {
            let room = max_bytes - line.len();
            let take = payload_len.min(room);
            line.extend_from_slice(&available[..take]);

            if payload_len > room {
                truncated = true;
            }
        } else if payload_len > 0 {
            truncated = true;
        }

        reader.consume(consume_len);

        if found_nl {
            break;
        }
    }

    if !saw_any {
        return Ok(None);
    }

    if line.ends_with(b"\r") {
        line.pop();
    }

    Ok(Some((
        String::from_utf8_lossy(&line).into_owned(),
        truncated,
    )))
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
