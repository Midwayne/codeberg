//! Supervised Node child process lifecycle, isolated env, and graceful shutdown.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use tokio::io::BufReader;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::protocol::{encode_frame, read_ready, WireCommand};
use super::transport::{
    drain_slots, run_reader, run_writer, FinishGuard, TurnSlot, WorkerDispatch,
};
use super::{ExecutionConfig, ExecutionError, TurnRequest};

pub use super::transport::TurnHandle;

const TURN_CHANNEL_CAPACITY: usize = 256;

/// Supervised Node child process multiplexing concurrent turns over framed stdio.
pub struct WorkerProcess {
    pid: u32,
    max_frame_bytes: usize,
    alive: Arc<AtomicBool>,
    dispatch: Arc<StdMutex<WorkerDispatch>>,
    shutdown_ack: AsyncMutex<Option<oneshot::Receiver<()>>>,
    child: AsyncMutex<Option<Child>>,
    reader_task: JoinHandle<()>,
    writer_task: JoinHandle<()>,
}

impl WorkerProcess {
    pub async fn spawn(config: &ExecutionConfig) -> Result<Arc<Self>, ExecutionError> {
        let mut child = build_command(config)?.spawn()?;
        let pid = child
            .id()
            .ok_or_else(|| ExecutionError::StartupFailed("missing child PID".to_string()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ExecutionError::StartupFailed("missing stdin pipe".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ExecutionError::StartupFailed("missing stdout pipe".to_string()))?;

        let mut reader = BufReader::new(stdout);
        if let Err(error) =
            read_ready(&mut reader, config.max_frame_bytes, config.startup_timeout).await
        {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(error);
        }

        let (writer_tx, writer_rx) = mpsc::unbounded_channel();
        let (ack_tx, ack_rx) = oneshot::channel();
        let alive = Arc::new(AtomicBool::new(true));
        let dispatch = Arc::new(StdMutex::new(WorkerDispatch {
            next_id: 1,
            slots: HashMap::new(),
            writer: Some(writer_tx),
        }));

        let writer_task = tokio::spawn(run_writer(stdin, writer_rx));
        let reader_task = tokio::spawn(run_reader(
            reader,
            config.max_frame_bytes,
            Arc::clone(&alive),
            Arc::clone(&dispatch),
            ack_tx,
        ));

        Ok(Arc::new(Self {
            pid,
            max_frame_bytes: config.max_frame_bytes,
            alive,
            dispatch,
            shutdown_ack: AsyncMutex::new(Some(ack_rx)),
            child: AsyncMutex::new(Some(child)),
            reader_task,
            writer_task,
        }))
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Assigns a monotonic turn ID, registers the receiver, and enqueues the start frame atomically.
    pub fn admit_turn(
        &self,
        request: TurnRequest,
        on_finish: Box<dyn FnOnce() + Send>,
    ) -> Result<TurnHandle, ExecutionError> {
        let finish = FinishGuard(Some(on_finish));
        let mut dispatch = self.dispatch.lock().expect("worker dispatch lock");

        if !self.is_alive() {
            return Err(ExecutionError::WorkerCrashed);
        }

        let writer = dispatch
            .writer
            .clone()
            .ok_or(ExecutionError::WorkerCrashed)?;
        let id = dispatch.next_id;
        let frame = encode_frame(
            &WireCommand::Start {
                id,
                request: Box::new(request),
            },
            self.max_frame_bytes,
        )?;
        let (tx, rx) = mpsc::channel(TURN_CHANNEL_CAPACITY);

        dispatch.next_id = id.saturating_add(1);
        dispatch.slots.insert(
            id,
            TurnSlot {
                tx,
                _finish: finish,
            },
        );

        if writer.send(frame).is_err() {
            dispatch.slots.remove(&id);
            return Err(ExecutionError::WorkerCrashed);
        }

        Ok(TurnHandle::new(
            id,
            self.pid,
            rx,
            writer,
            self.max_frame_bytes,
        ))
    }

    pub fn cancel_turn(&self, turn_id: u64) -> Result<(), ExecutionError> {
        let writer = self
            .dispatch
            .lock()
            .expect("worker dispatch lock")
            .writer
            .clone()
            .ok_or(ExecutionError::WorkerCrashed)?;
        let frame = encode_frame(&WireCommand::Cancel { id: turn_id }, self.max_frame_bytes)?;

        writer
            .send(frame)
            .map_err(|_| ExecutionError::WorkerCrashed)
    }

    /// Requests a graceful drain via `op: "shutdown"` and kills the child if it does not exit in time.
    pub async fn graceful_shutdown(&self, deadline: Duration) -> Result<(), ExecutionError> {
        let ack_rx = self.shutdown_ack.lock().await.take();
        let writer = self
            .dispatch
            .lock()
            .expect("worker dispatch lock")
            .writer
            .take();

        if let Some(writer) = writer {
            if let Ok(frame) = encode_frame(&WireCommand::Shutdown, self.max_frame_bytes) {
                let _ = writer.send(frame);
            }
        }

        let mut child_guard = self.child.lock().await;
        let Some(mut child) = child_guard.take() else {
            return Ok(());
        };

        let waited = timeout(deadline, async {
            if let Some(rx) = ack_rx {
                let _ = rx.await;
            }

            child.wait().await
        })
        .await;

        self.alive.store(false, Ordering::Release);

        let result = match waited {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(_)) => Err(ExecutionError::WorkerCrashed),
            Ok(Err(error)) => Err(ExecutionError::Io(error.kind())),
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Err(ExecutionError::ShutdownTimeout)
            }
        };

        self.reader_task.abort();
        self.writer_task.abort();
        drain_slots(&self.dispatch);

        result
    }
}

fn build_command(config: &ExecutionConfig) -> Result<Command, ExecutionError> {
    let node = config.node_bin.canonicalize()?;
    let bundle = config.bundle_path.canonicalize()?;

    let mut command = Command::new(node);
    command
        .arg(bundle)
        .env_clear()
        .env("HOME", &config.home)
        .env("CODEBERG_HOME", &config.home)
        .env(
            "CODEBERG_EXECUTION_MAX_CONCURRENCY",
            config.max_concurrency.max(1).to_string(),
        )
        .current_dir(&config.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    if let Some(url) = &config.daemon_url {
        command.env("CODEBERG_DAEMON_URL", url);
    }

    if config.demo_mode {
        command.env("CODEBERG_DEMO_AGENT", "1");
    }

    for (key, value) in &config.extra_env {
        command.env(key, value);
    }

    Ok(command)
}
