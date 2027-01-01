//! Stream consumption, pipelined ordered publishing, and tool observation recording.
use super::abort::AbortReason;
use super::executor::ExecutionEvent;
use super::handle::RunHandle;
use super::stream::normalize_start_chunk;
use super::types::{JournalEntry, RunStatus};
use serde_json::Value;
use std::io;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const MAX_UNSYNCED_CHUNKS: usize = 256;

pub(super) async fn consume_stream<F>(
    run: &Arc<RunHandle>,
    mut events: mpsc::Receiver<ExecutionEvent>,
    mut on_first_output: F,
) -> Result<(), String>
where
    F: FnMut(),
{
    let mut signal = run.abort_signal();
    let (pub_tx, pub_handle) = spawn_ordered_publisher(Arc::clone(run));
    let mut saw_output = false;

    let loop_result: Result<(), String> = async {
        loop {
            check_aborted(run)?;

            let next = tokio::select! {
                biased;
                reason = signal.cancelled() => return Err(reason.message().to_owned()),
                item = events.recv() => item,
            };

            check_aborted(run)?;

            let Some(event) = next else {
                break;
            };

            match event {
                ExecutionEvent::Chunk(mut chunk) => {
                    handle_chunk_metadata(run, &mut chunk);

                    if !saw_output && !is_control_chunk(&chunk) {
                        saw_output = true;
                        on_first_output();
                    }

                    let rx = run
                        .journal()
                        .enqueue(&JournalEntry::Chunk(chunk.clone()))
                        .map_err(|error| error.to_string())?;

                    pub_tx
                        .send((chunk, rx))
                        .await
                        .map_err(|_| "publish queue closed".to_owned())?;
                }
                ExecutionEvent::Tool(tool_value) => {
                    record_tool_observation(run, tool_value).await?;
                }
                ExecutionEvent::StreamError(message) => {
                    return Err(message);
                }
            }
        }

        Ok(())
    }
    .await;

    drop(pub_tx);
    let publish_result = pub_handle
        .await
        .unwrap_or_else(|error| Err(format!("publish task panicked: {error}")));

    loop_result?;
    publish_result?;

    let has_terminal = run.events().iter().any(|chunk| {
        matches!(
            chunk.get("type").and_then(Value::as_str),
            Some("finish" | "error" | "abort")
        )
    });

    if !has_terminal {
        return Err("Provider stream ended before completion.".to_owned());
    }

    Ok(())
}

pub(super) fn check_aborted(run: &RunHandle) -> Result<(), String> {
    if let Some(reason) = run.abort_reason() {
        return Err(reason.message().to_owned());
    }

    Ok(())
}

type PendingPublish = (Value, oneshot::Receiver<io::Result<()>>);

fn spawn_ordered_publisher(
    run: Arc<RunHandle>,
) -> (mpsc::Sender<PendingPublish>, JoinHandle<Result<(), String>>) {
    let (tx, mut rx) = mpsc::channel::<PendingPublish>(MAX_UNSYNCED_CHUNKS);

    let handle = tokio::spawn(async move {
        let mut first_error: Option<String> = None;

        while let Some((chunk, commit_rx)) = rx.recv().await {
            let outcome = match commit_rx.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err("journal commit cancelled".to_owned()),
            };

            match outcome {
                Ok(()) => run.push_event(chunk),
                Err(message) => {
                    if first_error.is_none() {
                        first_error = Some(message.clone());
                    }

                    run.abort(AbortReason::Error(message));
                }
            }
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    });

    (tx, handle)
}

fn handle_chunk_metadata(run: &RunHandle, chunk: &mut Value) {
    normalize_start_chunk(chunk, run.id());

    match chunk.get("type").and_then(Value::as_str) {
        Some("error") => {
            let text = chunk
                .get("errorText")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            run.update_record(|record| {
                record.status = RunStatus::Failed;
                record.error = text;
            });
        }
        Some("abort") => {
            run.update_record(|record| {
                record.status = RunStatus::Stopped;
            });
        }
        _ => {}
    }
}

async fn record_tool_observation(run: &RunHandle, tool_value: Value) -> Result<(), String> {
    let Value::Object(fields) = tool_value else {
        return Err("tool observation must be a JSON object".to_owned());
    };

    if let Err(error) = run
        .journal()
        .append(&JournalEntry::Tool(fields.clone()))
        .await
    {
        let message = error.to_string();
        run.abort(AbortReason::Error(message.clone()));

        return Err(message);
    }

    run.push_tool(Value::Object(fields));

    Ok(())
}

fn is_control_chunk(chunk: &Value) -> bool {
    matches!(
        chunk.get("type").and_then(Value::as_str),
        Some(
            "start"
                | "start-step"
                | "finish-step"
                | "finish"
                | "error"
                | "abort"
                | "message-metadata"
        )
    )
}
