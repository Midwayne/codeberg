//! Structured errors with stable HTTP statuses and codes for schedule and background stores.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum ScheduleError {
    InvalidInput(String),
    NotFound(String),
    Conflict(String),
    Stopping(String),
    InvalidData(String),
    Io(io::Error),
    Dispatcher(String),
}

impl ScheduleError {
    pub fn status(&self) -> u16 {
        match self {
            Self::InvalidInput(_) => 400,
            Self::NotFound(_) => 404,
            Self::Conflict(_) => 409,
            Self::Stopping(_) => 503,
            Self::InvalidData(_) | Self::Io(_) | Self::Dispatcher(_) => 500,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "INVALID_SCHEDULE",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::Stopping(_) => "SCHEDULER_STOPPING",
            Self::InvalidData(_) => "INVALID_STORAGE",
            Self::Io(_) => "IO_ERROR",
            Self::Dispatcher(_) => "DISPATCH_ERROR",
        }
    }

    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg)
            | Self::NotFound(msg)
            | Self::Conflict(msg)
            | Self::Stopping(msg)
            | Self::InvalidData(msg)
            | Self::Dispatcher(msg) => f.write_str(msg),
            Self::Io(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for ScheduleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidInput(_)
            | Self::NotFound(_)
            | Self::Conflict(_)
            | Self::Stopping(_)
            | Self::InvalidData(_)
            | Self::Dispatcher(_) => None,
        }
    }
}

impl From<io::Error> for ScheduleError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for ScheduleError {
    fn from(err: serde_json::Error) -> Self {
        Self::InvalidData(err.to_string())
    }
}
