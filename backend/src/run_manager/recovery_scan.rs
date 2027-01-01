//! Startup scan and checkpoint-status inspection delegating recovery to `crate::run_replay`.
use crate::run_replay::recover_run;
use crate::session_files::{directory, regular, valid_id};
use serde_json::Value;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

pub(super) async fn read_checkpoint_status(run_dir: &Path) -> io::Result<Option<String>> {
    let dir = run_dir.to_path_buf();

    tokio::task::spawn_blocking(move || read_checkpoint_status_blocking(&dir))
        .await
        .map_err(|error| io::Error::other(format!("status read failed: {error}")))?
}

fn read_checkpoint_status_blocking(run_dir: &Path) -> io::Result<Option<String>> {
    let folder = match directory(run_dir) {
        Ok(folder) => folder,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut file = match regular(&folder, "run.json") {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut json = String::new();
    file.read_to_string(&mut json)?;
    let value: Value = serde_json::from_str(&json)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    Ok(value
        .get("status")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned))
}

pub(super) fn scan_and_recover_runs(
    sessions_dir: &Path,
    now: i64,
) -> io::Result<Vec<(String, String)>> {
    let runs_root = sessions_dir.join(".runs");
    if !runs_root.exists() || runs_root.symlink_metadata()?.is_symlink() {
        return Ok(Vec::new());
    }

    let mut recovered = Vec::new();

    for chat_entry in fs::read_dir(&runs_root)? {
        let chat_entry = chat_entry?;
        let chat_path = chat_entry.path();
        let Some(chat_id) = chat_entry.file_name().to_str().map(ToOwned::to_owned) else {
            continue;
        };

        if !valid_id(&chat_id) || !chat_path.symlink_metadata()?.is_dir() {
            continue;
        }

        for run_entry in fs::read_dir(&chat_path)? {
            let run_entry = run_entry?;
            let run_path = run_entry.path();
            let Some(run_id) = run_entry.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };

            if !valid_id(&run_id) || !run_path.symlink_metadata()?.is_dir() {
                continue;
            }

            if read_checkpoint_status_blocking(&run_path)?.as_deref() == Some("running") {
                let result = recover_run(sessions_dir, &chat_id, &run_id, now)?;
                if result.modified {
                    recovered.push((chat_id.clone(), run_id));
                }
            }
        }
    }

    Ok(recovered)
}
