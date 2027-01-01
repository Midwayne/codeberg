//! `RunExecutor` adapter over `ExecutionSupervisor` plus append-only usage recording.
use codeberg_d::execution::{ExecutionSupervisor, TurnEvent, TurnRequest, TurnStatus};
use codeberg_d::run_manager::{
    BoxFuture, ExecutionEvent, ExecutionRequest, ExecutionStream, RunError, RunExecutor,
};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use time::OffsetDateTime;
use tokio::sync::mpsc;

/// Bridges `run_manager::RunExecutor` to the lazy `ExecutionSupervisor`.
pub(crate) struct SupervisorRunExecutor {
    project_id: String,
    home: PathBuf,
    daemon_url: String,
    supervisor: ExecutionSupervisor,
    failed_usage_writes: Arc<AtomicU64>,
    execution_configured: bool,
}

impl SupervisorRunExecutor {
    pub(crate) fn new(
        project_id: String,
        home: PathBuf,
        daemon_url: String,
        supervisor: ExecutionSupervisor,
        failed_usage_writes: Arc<AtomicU64>,
        execution_configured: bool,
    ) -> Self {
        Self {
            project_id,
            home,
            daemon_url,
            supervisor,
            failed_usage_writes,
            execution_configured,
        }
    }
}

impl RunExecutor for SupervisorRunExecutor {
    fn start(&self, request: ExecutionRequest) -> BoxFuture<'_, Result<ExecutionStream, RunError>> {
        Box::pin(async move {
            if !self.execution_configured {
                return Err(RunError::service_unavailable(
                    "execution_unconfigured",
                    "Execution worker script is not configured. Set CODEBERG_EXECUTION_SCRIPT or launch with codeberg.",
                ));
            }

            let mut turn = TurnRequest::production(
                self.project_id.clone(),
                request.chat_id,
                request.run_id,
                request.messages,
            );
            turn.selection = request.selection;
            turn.daemon_url = Some(self.daemon_url.clone());
            turn.home = Some(self.home.to_string_lossy().into_owned());

            let mut handle = self
                .supervisor
                .start_turn(turn)
                .await
                .map_err(|err| RunError::service_unavailable(err.code(), err.to_string()))?;

            let (tx, rx) = mpsc::channel(256);
            let mut signal = request.signal;
            let usage_dir = self.home.join("usage");
            let failed_usage = Arc::clone(&self.failed_usage_writes);

            tokio::spawn(async move {
                let mut cancelled = false;

                loop {
                    let next = if cancelled {
                        handle.next().await
                    } else {
                        tokio::select! {
                            biased;
                            _ = signal.cancelled() => {
                                cancelled = true;
                                let _ = handle.cancel().await;
                                continue;
                            }
                            item = handle.next() => item,
                        }
                    };

                    let Some(item) = next else {
                        break;
                    };

                    match item {
                        Ok(TurnEvent::Chunk(chunk)) => {
                            if tx.send(ExecutionEvent::Chunk(chunk)).await.is_err() {
                                let _ = handle.cancel().await;
                                break;
                            }
                        }
                        Ok(TurnEvent::Tool(tool)) => {
                            if tx.send(ExecutionEvent::Tool(tool)).await.is_err() {
                                let _ = handle.cancel().await;
                                break;
                            }
                        }
                        Ok(TurnEvent::Usage(usage)) => {
                            record_usage(&usage_dir, usage, &failed_usage);
                        }
                        Ok(TurnEvent::End {
                            status: TurnStatus::Failed,
                            error,
                        }) => {
                            let message =
                                error.unwrap_or_else(|| "Execution worker failed.".to_owned());
                            let _ = tx.send(ExecutionEvent::StreamError(message)).await;
                            break;
                        }
                        Ok(TurnEvent::End {
                            status: TurnStatus::Completed | TurnStatus::Cancelled,
                            ..
                        }) => break,
                        Err(err) => {
                            let _ = tx.send(ExecutionEvent::StreamError(err.to_string())).await;
                            break;
                        }
                    }
                }
            });

            Ok(ExecutionStream::new(rx))
        })
    }
}

pub(crate) fn record_usage(usage_dir: &Path, metric: Value, failed: &Arc<AtomicU64>) {
    let dir = usage_dir.to_path_buf();
    let counter = Arc::clone(failed);

    tokio::task::spawn_blocking(move || {
        if append_usage_line(&dir, &metric).is_err() {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });
}

fn append_usage_line(dir: &Path, metric: &Value) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;

    let ts = metric
        .get("timestamp")
        .and_then(Value::as_i64)
        .unwrap_or_else(codeberg_d::schedules::now_unix_ms);
    let secs = ts.div_euclid(1000);
    let dt =
        OffsetDateTime::from_unix_timestamp(secs).unwrap_or_else(|_| OffsetDateTime::now_utc());
    let name = format!("{:04}-{:02}.jsonl", dt.year(), u8::from(dt.month()));

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))?;
    let mut line = serde_json::to_vec(metric).map_err(std::io::Error::other)?;
    line.push(b'\n');
    file.write_all(&line)?;

    Ok(())
}
