//! Scoped session retention, vision gating, and teardown supervisor for Browser Use.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::config::BrowserConfig;
use super::error::BrowserError;
use super::policy::{require_permission, validate_task_input};
use super::protocol::{BrowserTaskOptions, BrowserTaskOutput, BrowserTaskStatus, BrowserUsage};
use super::registry::{SessionOwner, SessionRegistry};

/// Public snapshot of one retained browser session in a chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSessionInfo {
    pub session_id: String,
    pub busy: bool,
}

/// Supervises Browser Use sessions scoped by `(project_id, chat_id)`.
pub struct BrowserSupervisor {
    config: BrowserConfig,
    disabled: AtomicBool,
    registry: SessionRegistry,
}

impl BrowserSupervisor {
    /// Creates a new supervisor using `config`.
    pub fn new(config: BrowserConfig) -> Self {
        Self {
            disabled: AtomicBool::new(!config.enabled),
            config,
            registry: SessionRegistry::new(),
        }
    }

    /// Returns the configured default project identifier.
    pub fn default_project_id(&self) -> &str {
        &self.config.default_project_id
    }

    /// Returns the configured default chat identifier.
    pub fn default_chat_id(&self) -> &str {
        &self.config.default_chat_id
    }

    /// Executes a browser task, enforcing permissions, vision gating, and session ownership.
    pub async fn run_task(
        &self,
        project_id: &str,
        chat_id: &str,
        task: &str,
        options: BrowserTaskOptions,
        cancel: CancellationToken,
    ) -> Result<BrowserTaskOutput, BrowserError> {
        validate_task_input(task, &options)?;

        let owner = SessionOwner {
            project_id: project_id.to_string(),
            chat_id: chat_id.to_string(),
        };
        let combined = cancel.child_token();
        let task_id = self
            .registry
            .register_task(&owner, &self.config.settings_path, &combined)
            .await;

        let result = self.execute_task(&owner, task, &options, &combined).await;
        self.registry.unregister_task(&task_id).await;

        result
    }

    /// Lists retained sessions belonging to `(project_id, chat_id)`.
    pub async fn list_sessions(&self, project_id: &str, chat_id: &str) -> Vec<BrowserSessionInfo> {
        self.registry
            .list_sessions(project_id, chat_id, &self.config.settings_path)
            .await
    }

    /// Closes a single retained session owned by `(project_id, chat_id)`.
    pub async fn close_session(
        &self,
        project_id: &str,
        chat_id: &str,
        session_id: &str,
    ) -> Result<(), BrowserError> {
        let entry = self
            .registry
            .find_session(project_id, chat_id, &self.config.settings_path, session_id)
            .await?;

        self.registry.dispose_session(&entry).await;

        Ok(())
    }

    /// Cancels active tasks and closes all sessions owned by `(project_id, chat_id)`.
    pub async fn close_chat(&self, project_id: &str, chat_id: &str) {
        self.registry
            .teardown_matching(|owner, _| {
                owner.project_id == project_id && owner.chat_id == chat_id
            })
            .await;
    }

    /// Cancels active tasks and closes all sessions belonging to `project_id`.
    pub async fn close_project(&self, project_id: &str) {
        self.registry
            .teardown_matching(|owner, _| owner.project_id == project_id)
            .await;
    }

    /// Cancels active tasks and closes sessions tied to `settings_path`.
    pub async fn cancel_by_settings_path(&self, settings_path: &Path) {
        self.registry
            .teardown_matching(|_, path| path == Some(settings_path))
            .await;
    }

    /// Disables web/browser execution globally and immediately tears down all sessions.
    pub async fn disable_web(&self) {
        self.disabled.store(true, Ordering::Release);
        self.shutdown_all().await;
    }

    /// Cancels all active tasks and closes every retained browser worker.
    pub async fn shutdown_all(&self) {
        self.registry.teardown_matching(|_, _| true).await;
    }

    async fn execute_task(
        &self,
        owner: &SessionOwner,
        task: &str,
        options: &BrowserTaskOptions,
        cancel: &CancellationToken,
    ) -> Result<BrowserTaskOutput, BrowserError> {
        let vision =
            require_permission(&self.config, self.disabled.load(Ordering::Acquire)).await?;

        if cancel.is_cancelled() {
            return Err(BrowserError::Cancelled);
        }

        if options.session_id.is_none() && !self.config.has_vision {
            return Err(BrowserError::VisionRequired);
        }

        let entry = match options.session_id.as_deref() {
            Some(id) => {
                self.registry
                    .find_session(
                        &owner.project_id,
                        &owner.chat_id,
                        &self.config.settings_path,
                        id,
                    )
                    .await?
            }
            None => {
                self.registry
                    .create_session(&self.config, owner, cancel)
                    .await?
            }
        };

        if entry.worker.is_busy() {
            return Err(BrowserError::SessionBusy);
        }

        let keep_open = options.keep_open.unwrap_or(options.session_id.is_some());

        let worker_result = match entry.worker.run_task(task, keep_open, vision, cancel).await {
            Ok(result) => result,
            Err(BrowserError::SessionBusy) => return Err(BrowserError::SessionBusy),
            Err(err) => {
                self.registry.dispose_session(&entry).await;
                return Err(err);
            }
        };

        if let Some(usage) = worker_result.usage {
            self.record_usage(usage).await;
        }

        if cancel.is_cancelled() {
            self.registry.dispose_session(&entry).await;
            return Err(BrowserError::Cancelled);
        }

        let retained = keep_open
            && worker_result.keep_open
            && worker_result.status != BrowserTaskStatus::Error;
        entry.retained.store(retained, Ordering::Release);

        if !retained {
            self.registry.dispose_session(&entry).await;
        }

        let (session_id, kept_open) = if retained {
            (Some(entry.id.clone()), Some(true))
        } else if options.session_id.is_some() {
            (Some(entry.id.clone()), Some(false))
        } else {
            (None, None)
        };

        Ok(BrowserTaskOutput {
            status: worker_result.status,
            result: worker_result.result,
            urls: worker_result.urls,
            session_id,
            kept_open,
        })
    }

    async fn record_usage(&self, usage: BrowserUsage) {
        if let Some(sink) = &self.config.on_usage {
            let model = format!("{}:{}", self.config.provider, self.config.model);
            sink.record(&model, usage).await;
        }
    }
}
