use crate::api::{string, Error, Result, INVALID};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

static ACTIVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const UNAVAILABLE: Error = Error(501, "PICKER_UNAVAILABLE");

pub(super) async fn pick(body: &Value) -> Result<Response> {
    if !body.is_object() || body.get("initialPath").is_some_and(|p| !p.is_string()) {
        return Err(INVALID);
    }

    let initial = string(body, "initialPath");
    if !initial.is_empty()
        && (!Path::new(initial).is_absolute() || initial.contains(['\r', '\n', '\t', '\0']))
    {
        return Err(INVALID);
    }

    let _guard = ACTIVE.try_lock().map_err(|_| Error(409, "PICKER_BUSY"))?;
    let path = Path::new(initial)
        .canonicalize()
        .ok()
        .filter(|p| p.is_dir())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .ok_or(UNAVAILABLE)?;

    let output = tokio::time::timeout(Duration::from_secs(300), choose(&path))
        .await
        .map_err(|_| Error(408, "TIMEOUT"))??;
    if output.is_empty() {
        return Ok(Json(json!({ "cancelled": true })).into_response());
    }

    let selected = Path::new(&output);
    if !selected.is_absolute() || !selected.is_dir() || output.contains(['\r', '\n', '\t']) {
        return Err(Error(502, "INVALID_DIRECTORY"));
    }

    Ok(Json(json!({ "path": selected.canonicalize()? })).into_response())
}

async fn choose(path: &Path) -> Result<String> {
    for mut cmd in commands(path)? {
        let result = match cmd.kill_on_drop(true).output().await {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };

        if result.status.success() {
            return Ok(String::from_utf8_lossy(&result.stdout)
                .trim_end_matches(['\r', '\n'])
                .into());
        }

        if cfg!(target_os = "linux") && result.status.code() == Some(1) {
            return Ok(String::new());
        }

        return Err(Error(503, "PICKER_FAILED"));
    }

    Err(UNAVAILABLE)
}

fn commands(path: &Path) -> Result<Vec<Command>> {
    match std::env::consts::OS {
        "linux" => {
            if std::env::var_os("DISPLAY").is_none()
                && std::env::var_os("WAYLAND_DISPLAY").is_none()
            {
                return Err(UNAVAILABLE);
            }

            Ok(linux_commands(path))
        }
        "macos" => Ok(vec![macos_command(path)]),
        "windows" => Ok(vec![windows_command(path)]),
        _ => Err(UNAVAILABLE),
    }
}

fn macos_command(path: &Path) -> Command {
    const SCRIPT: &str = r#"on run argv
    try
        activate
        set initialFolder to POSIX file (item 1 of argv)
        return POSIX path of (choose folder with prompt "Choose a Codeberg project folder" default location initialFolder)
    on error number -128
        return ""
    end try
end run"#;

    let mut command = Command::new("/usr/bin/osascript");
    command.args(["-e", SCRIPT]).arg(path);

    command
}

fn windows_command(path: &Path) -> Command {
    const SCRIPT: &str = r#"Add-Type -AssemblyName System.Windows.Forms
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$picker = New-Object System.Windows.Forms.FolderBrowserDialog
$picker.SelectedPath = $env:CODEBERG_PICKER_START
$picker.ShowNewFolderButton = $false

try {
    if ($picker.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
        [Console]::WriteLine($picker.SelectedPath)
    }
} finally {
    $picker.Dispose()
}"#;

    let mut command = Command::new("powershell.exe");
    command
        .env("CODEBERG_PICKER_START", path)
        .args(["-NoProfile", "-STA", "-Command", SCRIPT]);

    command
}

fn linux_commands(path: &Path) -> Vec<Command> {
    let mut zenity = Command::new("zenity");
    zenity
        .args([
            "--file-selection",
            "--directory",
            "--title=Choose a Codeberg project folder",
        ])
        .arg(format!("--filename={}/", path.display()));

    let mut dialog = Command::new("kdialog");
    dialog
        .args([
            "--title",
            "Choose a Codeberg project folder",
            "--getexistingdirectory",
        ])
        .arg(path);

    vec![zenity, dialog]
}
