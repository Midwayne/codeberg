//! Stdio frame transport tasks and per-turn stream handles.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot};

use super::protocol::{encode_frame, read_frame, WireCommand, WireReply};
use super::{ExecutionError, TurnEvent};

pub(crate) struct FinishGuard(pub(crate) Option<Box<dyn FnOnce() + Send>>);

impl Drop for FinishGuard {
    fn drop(&mut self) {
        if let Some(callback) = self.0.take() {
            callback();
        }
    }
}

pub(crate) struct TurnSlot {
    pub(crate) tx: mpsc::Sender<Result<TurnEvent, ExecutionError>>,
    pub(crate) _finish: FinishGuard,
}

pub(crate) struct WorkerDispatch {
    pub(crate) next_id: u64,
    pub(crate) slots: HashMap<u64, TurnSlot>,
    pub(crate) writer: Option<mpsc::UnboundedSender<Vec<u8>>>,
}

/// Live stream handle for a single admitted turn on a worker process.
pub struct TurnHandle {
    id: u64,
    worker_pid: u32,
    rx: mpsc::Receiver<Result<TurnEvent, ExecutionError>>,
    writer: mpsc::UnboundedSender<Vec<u8>>,
    max_frame_bytes: usize,
    finished: bool,
}

impl std::fmt::Debug for TurnHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnHandle")
            .field("id", &self.id)
            .field("worker_pid", &self.worker_pid)
            .field("finished", &self.finished)
            .finish()
    }
}

impl TurnHandle {
    pub(crate) fn new(
        id: u64,
        worker_pid: u32,
        rx: mpsc::Receiver<Result<TurnEvent, ExecutionError>>,
        writer: mpsc::UnboundedSender<Vec<u8>>,
        max_frame_bytes: usize,
    ) -> Self {
        Self {
            id,
            worker_pid,
            rx,
            writer,
            max_frame_bytes,
            finished: false,
        }
    }

    pub fn turn_id(&self) -> u64 {
        self.id
    }

    pub fn worker_pid(&self) -> u32 {
        self.worker_pid
    }

    pub async fn next(&mut self) -> Option<Result<TurnEvent, ExecutionError>> {
        let item = self.rx.recv().await;

        match &item {
            None | Some(Err(_)) | Some(Ok(TurnEvent::End { .. })) => self.finished = true,
            Some(Ok(_)) => {}
        }

        item
    }

    pub async fn cancel(&self) -> Result<(), ExecutionError> {
        let frame = encode_frame(&WireCommand::Cancel { id: self.id }, self.max_frame_bytes)?;

        self.writer
            .send(frame)
            .map_err(|_| ExecutionError::WorkerCrashed)
    }
}

impl Drop for TurnHandle {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(frame) =
                encode_frame(&WireCommand::Cancel { id: self.id }, self.max_frame_bytes)
            {
                let _ = self.writer.send(frame);
            }
        }
    }
}

pub(crate) async fn run_writer(mut stdin: ChildStdin, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    while let Some(frame) = rx.recv().await {
        if stdin.write_all(&frame).await.is_err() || stdin.flush().await.is_err() {
            break;
        }
    }

    let _ = stdin.shutdown().await;
}

pub(crate) async fn run_reader(
    mut reader: BufReader<ChildStdout>,
    max_frame_bytes: usize,
    alive: Arc<AtomicBool>,
    dispatch: Arc<StdMutex<WorkerDispatch>>,
    ack_tx: oneshot::Sender<()>,
) {
    let mut ack = Some(ack_tx);

    loop {
        match read_frame(&mut reader, max_frame_bytes).await {
            Ok(Some(WireReply::Ready)) => {}
            Ok(Some(WireReply::Shutdown)) => {
                if let Some(tx) = ack.take() {
                    let _ = tx.send(());
                }
                break;
            }
            Ok(Some(reply)) => route_reply(&dispatch, reply).await,
            Ok(None) | Err(_) => break,
        }
    }

    alive.store(false, Ordering::Release);
    drain_slots(&dispatch);
}

async fn route_reply(dispatch: &Arc<StdMutex<WorkerDispatch>>, reply: WireReply) {
    let (id, payload, terminal) = match reply {
        WireReply::Event { id, data } => (id, Ok(TurnEvent::Chunk(data)), false),
        WireReply::Tool { id, data } => (id, Ok(TurnEvent::Tool(data)), false),
        WireReply::Usage { id, data } => (id, Ok(TurnEvent::Usage(data)), false),
        WireReply::Rejected { id, code } => (id, Err(ExecutionError::Rejected(code)), true),
        WireReply::End { id, status, error } => (id, Ok(TurnEvent::End { status, error }), true),
        WireReply::Ready | WireReply::Shutdown => return,
    };

    if terminal {
        let slot = dispatch
            .lock()
            .expect("worker dispatch lock")
            .slots
            .remove(&id);

        if let Some(slot) = slot {
            let _ = slot.tx.send(payload).await;
        }

        return;
    }

    let tx = dispatch
        .lock()
        .expect("worker dispatch lock")
        .slots
        .get(&id)
        .map(|slot| slot.tx.clone());

    if let Some(tx) = tx {
        let _ = tx.send(payload).await;
    }
}

pub(crate) fn drain_slots(dispatch: &Arc<StdMutex<WorkerDispatch>>) {
    let drained: Vec<TurnSlot> = {
        let mut guard = dispatch.lock().expect("worker dispatch lock");
        guard.writer = None;
        guard.slots.drain().map(|(_, slot)| slot).collect()
    };

    for slot in drained {
        let _ = slot.tx.try_send(Err(ExecutionError::WorkerCrashed));
    }
}
