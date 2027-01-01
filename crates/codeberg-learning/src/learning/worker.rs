//! Background `LearningWorker` executing queued Knowledge & Learning jobs and freshness scans.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use codeberg_llm::{LlmProvider, ModelTarget};
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::controller::KnowledgeEngine;
use crate::knowledge::watch::KnowledgeWatcher;

use super::queue_policy::is_job_enabled_by_settings;
use super::service::LearningRuntime;
use super::worker_dispatch::{execute_claimed_job, requires_learning_model};

const DEFAULT_TICK_INTERVAL: Duration = Duration::from_secs(2);
const DEFAULT_WATCH_INTERVAL: Duration = Duration::from_secs(120);

/// Resolved LLM provider and target model used by background Learning/Knowledge tasks.
#[derive(Clone)]
pub struct WorkerModel {
    pub provider: Arc<dyn LlmProvider>,
    pub target: ModelTarget,
}

/// Dynamic model resolver invoked on demand so settings/model changes take effect without restart.
#[async_trait]
pub trait WorkerModelResolver: Send + Sync {
    async fn learning_model(&self) -> Option<WorkerModel>;
    async fn judge_model(&self) -> Option<WorkerModel>;
}

/// Closure-backed `WorkerModelResolver` for ergonomic wiring in `RuntimeHub` and tests.
pub struct FnModelResolver<FL, FJ> {
    learning: FL,
    judge: FJ,
}

impl<FL, FJ> FnModelResolver<FL, FJ>
where
    FL: Fn() -> Option<WorkerModel> + Send + Sync,
    FJ: Fn() -> Option<WorkerModel> + Send + Sync,
{
    pub fn new(learning: FL, judge: FJ) -> Self {
        Self { learning, judge }
    }
}

#[async_trait]
impl<FL, FJ> WorkerModelResolver for FnModelResolver<FL, FJ>
where
    FL: Fn() -> Option<WorkerModel> + Send + Sync,
    FJ: Fn() -> Option<WorkerModel> + Send + Sync,
{
    async fn learning_model(&self) -> Option<WorkerModel> {
        (self.learning)()
    }

    async fn judge_model(&self) -> Option<WorkerModel> {
        (self.judge)()
    }
}

/// Timing configuration for `LearningWorker`.
#[derive(Debug, Clone, Copy)]
pub struct LearningWorkerConfig {
    pub tick_interval: Duration,
    pub watch_interval: Duration,
}

impl Default for LearningWorkerConfig {
    fn default() -> Self {
        Self {
            tick_interval: DEFAULT_TICK_INTERVAL,
            watch_interval: DEFAULT_WATCH_INTERVAL,
        }
    }
}

/// Per-project background worker claiming durable jobs, running freshness scans, and exposing live state.
pub struct LearningWorker {
    knowledge: Arc<KnowledgeEngine>,
    processing: Arc<AtomicBool>,
    cancel: CancellationToken,
    wake: Arc<Notify>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl LearningWorker {
    /// Spawns a background worker task for one project runtime.
    pub fn start(
        runtime: Arc<LearningRuntime>,
        knowledge: Arc<KnowledgeEngine>,
        models: Arc<dyn WorkerModelResolver>,
        project_roots: Vec<PathBuf>,
        config: LearningWorkerConfig,
    ) -> Self {
        let processing = Arc::new(AtomicBool::new(false));
        let cancel = CancellationToken::new();
        let wake = Arc::new(Notify::new());

        let loop_knowledge = Arc::clone(&knowledge);
        let loop_processing = Arc::clone(&processing);
        let loop_cancel = cancel.clone();
        let loop_wake = Arc::clone(&wake);

        let handle = tokio::spawn(async move {
            worker_loop(
                runtime,
                loop_knowledge,
                models,
                project_roots,
                config,
                loop_processing,
                loop_cancel,
                loop_wake,
            )
            .await;
        });

        Self {
            knowledge,
            processing,
            cancel,
            wake,
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Returns whether the worker is actively executing a job right now.
    pub fn is_processing(&self) -> bool {
        self.processing.load(Ordering::Acquire)
    }

    /// Wakes the worker loop immediately to check newly queued jobs.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Gracefully stops the worker loop, cancels any active codebase study, and awaits exit.
    pub async fn shutdown(&self) {
        self.cancel.cancel();
        self.knowledge.cancel_study();
        self.wake.notify_waiters();

        if let Some(handle) = self.handle.lock().await.take() {
            let _ = handle.await;
        }
    }

    /// Runs one deterministic recovery + drain pass (useful for tests and manual catch-up).
    pub async fn tick_once(
        runtime: &LearningRuntime,
        knowledge: &KnowledgeEngine,
        models: &dyn WorkerModelResolver,
        project_roots: &[PathBuf],
        processing: &AtomicBool,
        cancel: &CancellationToken,
    ) -> Result<usize, LearningError> {
        if cancel.is_cancelled() || !runtime.env_enabled() {
            return Ok(0);
        }

        let now = Utc::now();
        let _ = runtime.queue.recover_expired(now);
        let _ = runtime.queue.recover_after_outage(now);

        let mut executed = 0usize;

        loop {
            if cancel.is_cancelled() {
                break;
            }

            let settings = runtime.settings()?;

            if !settings.enabled {
                break;
            }

            let has_model = models.learning_model().await.is_some();
            let claimed = runtime.queue.claim_matching(false, Utc::now(), |job| {
                is_job_enabled_by_settings(job, &settings)
                    && (!requires_learning_model(job.kind) || has_model)
            })?;

            let Some(job) = claimed else {
                break;
            };

            let _guard = ProcessingGuard::enter(processing);
            execute_claimed_job(
                runtime,
                knowledge,
                models,
                project_roots,
                &job,
                &settings,
                cancel.child_token(),
            )
            .await?;
            executed += 1;
        }

        Ok(executed)
    }
}

impl Drop for LearningWorker {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.knowledge.cancel_study();
    }
}

#[allow(clippy::too_many_arguments)]
async fn worker_loop(
    runtime: Arc<LearningRuntime>,
    knowledge: Arc<KnowledgeEngine>,
    models: Arc<dyn WorkerModelResolver>,
    project_roots: Vec<PathBuf>,
    config: LearningWorkerConfig,
    processing: Arc<AtomicBool>,
    cancel: CancellationToken,
    wake: Arc<Notify>,
) {
    let watcher = KnowledgeWatcher::new(knowledge.store().clone(), project_roots.clone());
    let mut last_watch: Option<Instant> = None;

    loop {
        if cancel.is_cancelled() {
            break;
        }

        maybe_scan_watcher(&runtime, &watcher, config.watch_interval, &mut last_watch).await;

        let _ = LearningWorker::tick_once(
            &runtime,
            &knowledge,
            models.as_ref(),
            &project_roots,
            &processing,
            &cancel,
        )
        .await;

        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = wake.notified() => {}
            _ = tokio::time::sleep(config.tick_interval) => {}
        }
    }

    watcher.stop().await;
}

async fn maybe_scan_watcher(
    runtime: &LearningRuntime,
    watcher: &KnowledgeWatcher,
    interval: Duration,
    last_watch: &mut Option<Instant>,
) {
    if !runtime.env_enabled() {
        return;
    }

    let due = last_watch.is_none_or(|prev| prev.elapsed() >= interval);

    if !due {
        return;
    }

    let Ok(settings) = runtime.settings() else {
        return;
    };

    if settings.enabled && settings.knowledge && settings.knowledge_refresh {
        let _ = watcher.scan_once().await;
    }

    *last_watch = Some(Instant::now());
}

struct ProcessingGuard<'a> {
    flag: &'a AtomicBool,
}

impl<'a> ProcessingGuard<'a> {
    fn enter(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self { flag }
    }
}

impl Drop for ProcessingGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}
