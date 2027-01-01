//! Serialize preference reads, commits and worker transitions under a single owner.
//! Only disposable fixtures currently instantiate this type.
use super::{agent_environment, propose, ChangeError, Preferences, Proposal};
use crate::managed_search::{Operation, PublicStatus};
use crate::settings_file::{self, Destination};
use axum::http::StatusCode;
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::{spawn, spawn_blocking};

pub trait Controls: Send + Sync + 'static {
    fn cancel_browsers(&self) -> impl Future<Output = Result<(), SettingsError>> + Send;
    fn search(&self, operation: Operation) -> impl Future<Output = Option<PublicStatus>> + Send;
}

#[derive(Debug)]
pub enum SettingsError {
    Rejected(ChangeError),
    Changed,
    Storage,
    Interrupted,
    /// The off switch is durable but Node did not confirm worker cleanup.
    CancellationUnconfirmed,
}

impl SettingsError {
    /// Both HTTP boundaries report the same status and user-facing explanation.
    pub fn details(&self) -> (StatusCode, &'static str, &str) {
        let unavailable = StatusCode::SERVICE_UNAVAILABLE;

        match self {
            SettingsError::Rejected(ChangeError::BadRequest(message)) => {
                (StatusCode::BAD_REQUEST, "invalid_tool_change", message)
            }
            SettingsError::Rejected(ChangeError::InvalidFile(message)) => {
                (unavailable, "invalid_tool_settings", message)
            }
            SettingsError::Changed => (
                StatusCode::CONFLICT,
                "settings_changed",
                "Reload Tools before saving again.",
            ),
            SettingsError::Storage => (
                unavailable,
                "settings_storage",
                "Check storage and reload Tools before retrying.",
            ),
            SettingsError::Interrupted => (
                unavailable,
                "settings_interrupted",
                "Save unconfirmed. Reload Tools before retrying.",
            ),
            SettingsError::CancellationUnconfirmed => (
                unavailable,
                "browser_cleanup_unconfirmed",
                "Browser Use is off. Restart Codeberg to ensure all browser tasks have stopped.",
            ),
        }
    }
}

enum Transition {
    Restore,
    Update(Value),
}

struct Configured {
    preferences: Preferences,
    worker: Option<PublicStatus>,
}

impl Configured {
    fn snapshot(self) -> Value {
        self.preferences.snapshot(self.worker)
    }
}

pub struct Owner<C> {
    home: PathBuf,
    controls: Arc<C>,
    gate: Arc<Mutex<()>>,
}

impl<C: Controls> Owner<C> {
    pub fn new(home: &Path, controls: Arc<C>) -> Self {
        Self {
            home: home.to_owned(),
            controls,
            gate: Arc::default(),
        }
    }

    pub async fn current(&self) -> Result<Value, SettingsError> {
        let _guard = self.gate.lock().await;
        let home = self.home.clone();
        let preferences = load(home).await?;

        let inspect = Operation::Inspect(preferences.use_managed());
        let worker = self.controls.search(inspect).await;
        Ok(preferences.snapshot(worker))
    }

    pub async fn update(&self, change: Value) -> Result<Value, SettingsError> {
        self.transition(Transition::Update(change))
            .await
            .map(Configured::snapshot)
    }

    pub async fn restore(&self) -> Result<Value, SettingsError> {
        self.transition(Transition::Restore)
            .await
            .map(Configured::snapshot)
    }

    /// Each turn refreshes the service. A read failure disables all optional tools.
    pub async fn environment(&self) -> BTreeMap<&'static str, String> {
        let path = self.home.join("tool-settings.json");
        let Some(path) = path.to_str() else {
            return agent_environment("", None, None);
        };
        match self.transition(Transition::Restore).await {
            Ok(state) => agent_environment(path, Some(&state.preferences), state.worker.as_ref()),
            Err(_) => agent_environment(path, None, None),
        }
    }

    async fn transition(&self, action: Transition) -> Result<Configured, SettingsError> {
        let guard = self.gate.clone().lock_owned().await;
        let home = self.home.clone();
        let controls = self.controls.clone();

        // Once admitted, finish the transition even if the HTTP caller disappears.
        spawn(async move {
            let _guard = guard;
            let preferences = match action {
                Transition::Restore => load(home).await?,
                Transition::Update(change) => {
                    let proposal = spawn_blocking(move || commit(&home, &change))
                        .await
                        .map_err(|_| SettingsError::Interrupted)??;

                    if proposal.next["browserUse"] == false {
                        controls.cancel_browsers().await?;
                    }

                    proposal.preferences
                }
            };

            let operation = Operation::Configure(preferences.use_managed());
            let worker = controls.search(operation).await;
            Ok(Configured {
                preferences,
                worker,
            })
        })
        .await
        .map_err(|_| SettingsError::Interrupted)?
    }
}

async fn load(home: PathBuf) -> Result<Preferences, SettingsError> {
    spawn_blocking(move || {
        let stored = read(&home)?;
        Preferences::resolve(stored.as_deref())
            .map_err(ChangeError::InvalidFile)
            .map_err(SettingsError::Rejected)
    })
    .await
    .map_err(|_| SettingsError::Interrupted)?
}

fn read(home: &Path) -> Result<Option<String>, SettingsError> {
    let bytes = settings_file::read(&home.join("tool-settings.json"))
        .map_err(|_| SettingsError::Storage)?;
    bytes
        .map(String::from_utf8)
        .transpose()
        .map_err(|_| SettingsError::Storage)
}

fn commit(home: &Path, change: &Value) -> Result<Proposal, SettingsError> {
    let previous = read(home)?;
    let proposal = propose(previous.as_deref(), change).map_err(SettingsError::Rejected)?;
    let text = proposal.document().map_err(|_| SettingsError::Storage)?;

    let published = Destination::Tools
        .publish_if(home, text.as_bytes(), |current| {
            current == previous.as_deref().map(str::as_bytes)
        })
        .map_err(|_| SettingsError::Storage)?;
    if !published {
        return Err(SettingsError::Changed);
    }

    Ok(proposal)
}
