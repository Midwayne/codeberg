//! Structured session errors with stable API codes and input validation helpers.
use std::fmt;
use std::io;

const MAX_SESSION_ID_LEN: usize = 64;
const MAX_MESSAGE_ID_LEN: usize = 200;
const MAX_SESSION_TITLE_LEN: usize = 200;

#[derive(Debug)]
pub enum SessionError {
    InvalidId(String),
    InvalidMessageId(String),
    InvalidTitle(String),
    MixedStore(String),
    Conflict(String),
    Busy(String),
    Symlink(String),
    Corrupt(String),
    Io(io::Error),
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
}

impl SessionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId(_) => "invalid_session_id",
            Self::InvalidMessageId(_) => "invalid_message_id",
            Self::InvalidTitle(_) => "invalid_title",
            Self::MixedStore(_) => "mixed_session_store",
            Self::Conflict(_) => "revision_conflict",
            Self::Busy(_) => "store_busy",
            Self::Symlink(_) => "symlink_rejected",
            Self::Corrupt(_) => "corrupt_session",
            Self::Io(_) => "io_error",
            Self::Sqlite(_) => "sqlite_error",
            Self::Json(_) => "json_error",
        }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(msg)
            | Self::InvalidMessageId(msg)
            | Self::InvalidTitle(msg)
            | Self::MixedStore(msg)
            | Self::Conflict(msg)
            | Self::Busy(msg)
            | Self::Symlink(msg)
            | Self::Corrupt(msg) => f.write_str(msg),
            Self::Io(err) => write!(f, "session I/O error: {err}"),
            Self::Sqlite(err) => write!(f, "session SQLite error: {err}"),
            Self::Json(err) => write!(f, "session JSON error: {err}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<io::Error> for SessionError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<rusqlite::Error> for SessionError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err)
    }
}

impl From<serde_json::Error> for SessionError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

pub fn is_valid_session_id(id: &str) -> bool {
    (1..=MAX_SESSION_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn is_valid_message_id(id: &str) -> bool {
    let units = id.encode_utf16().count();
    units > 0 && units <= MAX_MESSAGE_ID_LEN
}

pub fn normalize_session_title(value: &str) -> Option<String> {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let units = collapsed.encode_utf16().count();

    (units > 0 && units <= MAX_SESSION_TITLE_LEN).then_some(collapsed)
}

pub(crate) fn require_session_id(id: &str) -> Result<(), SessionError> {
    if is_valid_session_id(id) {
        return Ok(());
    }

    Err(SessionError::InvalidId(format!(
        "invalid session id '{id}': expected 1..=64 ASCII alphanumeric, '-' or '_' characters"
    )))
}
