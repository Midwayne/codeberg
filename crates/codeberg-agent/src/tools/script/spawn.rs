//! Subprocess spawn, environment isolation, error types, and process-group kill for `run_script`.

use std::io;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Stdio;

use thiserror::Error;
use tokio::process::{Child, Command};

use super::prelude::SCRIPT_PRELUDE;

const KEEP_ENV_KEYS: &[&str] = &["PATH", "SYSTEMROOT", "LANG", "LC_ALL"];
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Errors raised while spawning or supervising the Python child process.
#[derive(Debug, Error)]
pub enum ScriptProcessError {
    #[error(
        "Python interpreter not found: {python}. Install Python 3 or set CODEBERG_SCRIPT_PYTHON."
    )]
    PythonNotFound { python: String },

    #[error("script execution cancelled")]
    Cancelled,

    #[error("script process I/O error: {0}")]
    Io(#[from] io::Error),
}

impl ScriptProcessError {
    /// Stable machine-readable error code surfaced to the model and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::PythonNotFound { .. } => "python_not_found",
            Self::Cancelled => "script_cancelled",
            Self::Io(_) => "script_io_error",
        }
    }
}

/// Spawns Python with the embedded prelude and an isolated environment.
pub(super) fn spawn_python(
    python: &str,
    script_path: &Path,
    tool_names: &[String],
    workdir: &Path,
) -> Result<Child, ScriptProcessError> {
    let tools_json = serde_json::to_string(tool_names).unwrap_or_else(|_| "[]".to_string());
    let mut cmd = Command::new(python);

    cmd.args(["-I", "-u", "-c", SCRIPT_PRELUDE])
        .arg(script_path)
        .arg(tools_json)
        .current_dir(workdir)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    for key in KEEP_ENV_KEYS {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }

    cmd.env("HOME", workdir)
        .env("TMPDIR", workdir)
        .env("TEMP", workdir)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1");

    #[cfg(unix)]
    cmd.process_group(0);

    cmd.spawn().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ScriptProcessError::PythonNotFound {
                python: python.to_string(),
            }
        } else {
            ScriptProcessError::Io(err)
        }
    })
}

/// Terminates the Python child process and its full process group / tree.
pub(super) async fn kill_tree(child: &mut Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(raw_pid) = pid {
        if let Some(target) = rustix::process::Pid::from_raw(raw_pid as i32) {
            let _ = rustix::process::kill_process_group(target, rustix::process::Signal::KILL);
        }
    }

    #[cfg(not(unix))]
    if let Some(raw_pid) = pid {
        let mut kill_cmd = Command::new("taskkill");
        kill_cmd
            .args(["/PID", &raw_pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        kill_cmd.creation_flags(CREATE_NO_WINDOW);

        let _ = kill_cmd.status().await;
    }

    let _ = child.kill().await;
}
