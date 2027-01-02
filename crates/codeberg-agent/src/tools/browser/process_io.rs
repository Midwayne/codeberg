//! Low-level worker command construction, bounded line reading, and process-group signaling.

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(not(unix))]
use std::process::Stdio;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStdout, Command};

use super::config::{BrowserConfig, BROWSER_USE_VERSION};
use super::error::BrowserError;
use super::worker::BROWSER_WORKER;

const MAX_WORKER_LINE_BYTES: usize = 1_000_000;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(super) fn build_command(config: &BrowserConfig) -> Command {
    if let Some(parts) = config.worker_command.as_ref().filter(|p| !p.is_empty()) {
        let mut cmd = Command::new(&parts[0]);
        cmd.args(&parts[1..]);
        return cmd;
    }

    let mut cmd = Command::new(&config.uv_bin);
    cmd.args([
        "run",
        "--no-project",
        "--no-config",
        "--python",
        ">=3.11,<4.0",
        "--with",
        &format!("browser-use=={BROWSER_USE_VERSION}"),
        "python",
        "-I",
        "-u",
        "-c",
        BROWSER_WORKER,
    ]);

    cmd
}

pub(super) async fn read_one_line(
    stdout: &mut ChildStdout,
    buffer: &mut Vec<u8>,
) -> Result<String, BrowserError> {
    let mut chunk = [0u8; 4096];

    loop {
        if let Some(pos) = buffer.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buffer.drain(..=pos).collect();
            let trailing = String::from_utf8_lossy(buffer);

            if !trailing.trim().is_empty() {
                return Err(BrowserError::InvalidResponse(
                    "unexpected trailing worker output".to_string(),
                ));
            }

            let line = String::from_utf8(line_bytes[..line_bytes.len() - 1].to_vec())
                .map_err(|err| BrowserError::InvalidResponse(err.to_string()))?;

            return Ok(line);
        }

        let n = stdout
            .read(&mut chunk)
            .await
            .map_err(|_| BrowserError::WorkerExited)?;

        if n == 0 {
            return Err(BrowserError::WorkerExited);
        }

        if buffer.len() + n > MAX_WORKER_LINE_BYTES {
            return Err(BrowserError::OutputLimitExceeded);
        }

        buffer.extend_from_slice(&chunk[..n]);
    }
}

pub(super) async fn signal_group(child: &mut Child, pid: Option<u32>, force_kill: bool) {
    #[cfg(unix)]
    if let Some(raw_pid) = pid {
        if let Some(target) = rustix::process::Pid::from_raw(raw_pid as i32) {
            let signal = if force_kill {
                rustix::process::Signal::KILL
            } else {
                rustix::process::Signal::TERM
            };
            let _ = rustix::process::kill_process_group(target, signal);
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

    if force_kill {
        let _ = child.kill().await;
    }
}

pub(super) fn kill_group_sync(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(raw_pid) = pid {
        if let Some(target) = rustix::process::Pid::from_raw(raw_pid as i32) {
            let _ = rustix::process::kill_process_group(target, rustix::process::Signal::KILL);
        }
    }

    #[cfg(not(unix))]
    if let Some(raw_pid) = pid {
        let mut kill_cmd = std::process::Command::new("taskkill");
        kill_cmd
            .args(["/PID", &raw_pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        kill_cmd.creation_flags(CREATE_NO_WINDOW);

        let _ = kill_cmd.spawn();
    }
}
