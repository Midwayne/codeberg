//! Structured errors with stable codes returned by Browser Use supervision.

use thiserror::Error;

/// Structured errors returned by the Browser Use supervisor and worker.
#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("Browser Use is disabled.")]
    Disabled,

    #[error("Browser Use is disabled in Settings -> Tools.")]
    DisabledInSettings,

    #[error("Invalid saved tool settings: {0}")]
    InvalidSettings(String),

    #[error(
        "Browser Use requires a model with vision enabled in models.yml (inputs: [text, vision])."
    )]
    VisionRequired,

    #[error("{0}")]
    InvalidInput(String),

    #[error("Browser session is unavailable. It may have been closed or Codeberg restarted.")]
    SessionUnavailable,

    #[error("Browser session is busy. Wait for its current task to finish.")]
    SessionBusy,

    #[error("Browser task cancelled. Actions already performed may have taken effect.")]
    Cancelled,

    #[error("Browser Use could not start: {0}")]
    SpawnFailed(String),

    #[error("Invalid Browser Use worker response: {0}")]
    InvalidResponse(String),

    #[error("Browser worker exceeded its output limit.")]
    OutputLimitExceeded,

    #[error("Browser session ended unexpectedly. Check uv, network access, and Chrome/Chromium.")]
    WorkerExited,
}

impl BrowserError {
    /// Stable machine-readable error code surfaced to the model and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Disabled | Self::DisabledInSettings => "browser_disabled",
            Self::InvalidSettings(_) => "browser_invalid_settings",
            Self::VisionRequired => "browser_vision_required",
            Self::InvalidInput(_) => "browser_invalid_input",
            Self::SessionUnavailable => "browser_session_unavailable",
            Self::SessionBusy => "browser_session_busy",
            Self::Cancelled => "browser_cancelled",
            Self::SpawnFailed(_) => "browser_spawn_failed",
            Self::InvalidResponse(_) => "browser_invalid_response",
            Self::OutputLimitExceeded => "browser_output_limit",
            Self::WorkerExited => "browser_worker_exited",
        }
    }
}
