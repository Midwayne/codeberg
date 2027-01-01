//! Supervised on-demand Node execution worker and idle process reclamation.

mod idle;
pub mod protocol;
mod sanitize;
pub mod supervisor;
mod transport;
pub mod worker;

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

pub use protocol::{DEFAULT_MAX_FRAME_BYTES, PROTOCOL_VERSION};
pub use supervisor::{ExecutionSupervisor, SupervisorSnapshot};
pub use worker::TurnHandle;

const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_MAX_RESTARTS: usize = 3;
const DEFAULT_MAX_CONCURRENCY: usize = 4;

/// Configuration for one supervised Node execution worker isolation boundary.
#[derive(Debug, Clone)]
pub struct ExecutionConfig {
    pub node_bin: PathBuf,
    pub bundle_path: PathBuf,
    pub home: PathBuf,
    pub daemon_url: Option<String>,
    pub idle_timeout: Duration,
    pub startup_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub max_restarts: usize,
    pub max_frame_bytes: usize,
    pub max_concurrency: usize,
    pub demo_mode: bool,
    pub extra_env: Vec<(String, String)>,
}

impl ExecutionConfig {
    pub fn new(node_bin: PathBuf, bundle_path: PathBuf, home: PathBuf) -> Self {
        Self {
            node_bin,
            bundle_path,
            home,
            daemon_url: None,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            startup_timeout: DEFAULT_STARTUP_TIMEOUT,
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
            max_restarts: DEFAULT_MAX_RESTARTS,
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            max_concurrency: DEFAULT_MAX_CONCURRENCY,
            demo_mode: false,
            extra_env: Vec::new(),
        }
    }
}

/// Request payload sent to the on-demand Node execution worker.
#[derive(Debug, Clone, Default)]
pub struct TurnRequest {
    pub prompt: Option<String>,
    pub project_id: Option<String>,
    pub chat_id: Option<String>,
    pub run_id: Option<String>,
    pub messages: Option<Vec<Value>>,
    pub selection: Option<Value>,
    pub daemon_url: Option<String>,
    pub home: Option<String>,
    pub task: Option<Value>,
}

impl TurnRequest {
    pub fn prompt(text: impl Into<String>) -> Self {
        Self {
            prompt: Some(text.into()),
            ..Self::default()
        }
    }

    pub fn production(
        project_id: impl Into<String>,
        chat_id: impl Into<String>,
        run_id: impl Into<String>,
        messages: Vec<Value>,
    ) -> Self {
        Self {
            project_id: Some(project_id.into()),
            chat_id: Some(chat_id.into()),
            run_id: Some(run_id.into()),
            messages: Some(messages),
            ..Self::default()
        }
    }

    pub fn task(task: Value) -> Self {
        Self {
            task: Some(task),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStatus {
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectCode {
    Busy,
    StaleId,
    Closed,
}

/// Events streamed back from the Node execution worker for one admitted turn.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnEvent {
    Chunk(Value),
    Tool(Value),
    Usage(Value),
    End {
        status: TurnStatus,
        error: Option<String>,
    },
}

/// Stable, secret-free errors returned by the execution protocol and supervisor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionError {
    StartupTimeout,
    StartupFailed(String),
    ShutdownTimeout,
    FrameTooLarge,
    InvalidFrame,
    Rejected(RejectCode),
    WorkerCrashed,
    RestartLimitExceeded,
    Closed,
    Io(io::ErrorKind),
}

impl ExecutionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::StartupTimeout => "execution_startup_timeout",
            Self::StartupFailed(_) => "execution_startup_failed",
            Self::ShutdownTimeout => "execution_shutdown_timeout",
            Self::FrameTooLarge => "execution_frame_too_large",
            Self::InvalidFrame => "execution_invalid_frame",
            Self::Rejected(RejectCode::Busy) => "execution_busy",
            Self::Rejected(RejectCode::StaleId) => "execution_stale_id",
            Self::Rejected(RejectCode::Closed) => "execution_closed",
            Self::WorkerCrashed => "execution_worker_crashed",
            Self::RestartLimitExceeded => "execution_restart_limit_exceeded",
            Self::Closed => "execution_supervisor_closed",
            Self::Io(_) => "execution_io_error",
        }
    }
}

impl fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StartupTimeout => write!(f, "execution worker startup timed out"),
            Self::StartupFailed(reason) => write!(f, "execution worker startup failed: {reason}"),
            Self::ShutdownTimeout => write!(f, "execution worker shutdown timed out"),
            Self::FrameTooLarge => write!(f, "execution frame exceeded maximum size"),
            Self::InvalidFrame => write!(f, "invalid execution protocol frame"),
            Self::Rejected(code) => write!(f, "execution turn rejected: {code:?}"),
            Self::WorkerCrashed => write!(f, "execution worker exited before turn completed"),
            Self::RestartLimitExceeded => write!(f, "execution worker exceeded restart limit"),
            Self::Closed => write!(f, "execution supervisor is closed"),
            Self::Io(kind) => write!(f, "execution transport I/O error: {kind:?}"),
        }
    }
}

impl std::error::Error for ExecutionError {}

impl From<io::Error> for ExecutionError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}
