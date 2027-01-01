//! Symlink-safe synchronous disk I/O for `<sessions_dir>/.jobs/<chat_id>/<job_id>.json`.

use super::fs_ops::{ensure_nested_dir, open_dir_nofollow, with_project_lock, write_json_atomic};
use super::{is_valid_background_job_id, is_valid_id, BackgroundJob, ScheduleError, JOBS_DIR};
use std::fs;
use std::path::Path;

#[cfg(not(unix))]
use super::fs_ops::read_regular_path;
#[cfg(unix)]
use super::fs_ops::{open_subdir_nofollow, read_regular_nofollow};

pub(crate) fn read_job(
    sessions_dir: &Path,
    chat_id: &str,
    id: &str,
) -> Result<Option<BackgroundJob>, ScheduleError> {
    validate_job_key(chat_id, id)?;

    with_project_lock(sessions_dir, false, || {
        read_job_unlocked(sessions_dir, chat_id, id)
    })
}

pub(crate) fn write_job(sessions_dir: &Path, job: &BackgroundJob) -> Result<(), ScheduleError> {
    validate_job_key(&job.chat_id, &job.id)?;

    with_project_lock(sessions_dir, true, || {
        let dir_handle = ensure_nested_dir(sessions_dir, &[JOBS_DIR, &job.chat_id])?;
        let dir_path = sessions_dir.join(JOBS_DIR).join(&job.chat_id);
        let file_name = format!("{}.json", job.id);

        write_json_atomic(&dir_handle, &dir_path, &file_name, job)
    })
}

pub(crate) fn scan_jobs(
    sessions_dir: &Path,
    chat_scope: Option<&str>,
) -> Result<Vec<BackgroundJob>, ScheduleError> {
    if let Some(chat_id) = chat_scope {
        if !is_valid_id(chat_id) {
            return Err(ScheduleError::InvalidInput(
                "Invalid background job ID.".into(),
            ));
        }
    }

    let root = sessions_dir.join(JOBS_DIR);
    let Some(_root_handle) = open_dir_nofollow(&root)? else {
        return Ok(Vec::new());
    };

    let mut records = Vec::new();
    let chats = collect_chat_dirs(&root, chat_scope)?;

    for chat_id in chats {
        let chat_dir = root.join(&chat_id);
        let Some(_chat_handle) = open_dir_nofollow(&chat_dir)? else {
            continue;
        };

        for entry in fs::read_dir(&chat_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(file_name) = name.to_str() else {
                continue;
            };
            let Some(id) = file_name.strip_suffix(".json") else {
                continue;
            };

            if !is_valid_background_job_id(id) || !entry.file_type()?.is_file() {
                continue;
            }

            if let Some(job) = read_job(sessions_dir, &chat_id, id)? {
                records.push(job);
            }
        }
    }

    records.sort_by_key(|job| std::cmp::Reverse(job.created_at));

    Ok(records)
}

#[cfg(unix)]
fn read_job_unlocked(
    sessions_dir: &Path,
    chat_id: &str,
    id: &str,
) -> Result<Option<BackgroundJob>, ScheduleError> {
    let Some(sessions) = open_dir_nofollow(sessions_dir)? else {
        return Ok(None);
    };

    let Some(jobs_dir) = open_subdir_nofollow(&sessions, JOBS_DIR)? else {
        return Ok(None);
    };

    let Some(chat_dir) = open_subdir_nofollow(&jobs_dir, chat_id)? else {
        return Ok(None);
    };

    let file_name = format!("{id}.json");
    let Some(bytes) = read_regular_nofollow(&chat_dir, &file_name)? else {
        return Ok(None);
    };

    parse_job(&bytes, chat_id, id).map(Some)
}

#[cfg(not(unix))]
fn read_job_unlocked(
    sessions_dir: &Path,
    chat_id: &str,
    id: &str,
) -> Result<Option<BackgroundJob>, ScheduleError> {
    let path = sessions_dir
        .join(JOBS_DIR)
        .join(chat_id)
        .join(format!("{id}.json"));

    let Some(bytes) = read_regular_path(&path)? else {
        return Ok(None);
    };

    parse_job(&bytes, chat_id, id).map(Some)
}

fn validate_job_key(chat_id: &str, id: &str) -> Result<(), ScheduleError> {
    if !is_valid_id(chat_id) || !is_valid_background_job_id(id) {
        return Err(ScheduleError::InvalidInput(
            "Invalid background job ID.".into(),
        ));
    }

    Ok(())
}

fn parse_job(bytes: &[u8], chat_id: &str, id: &str) -> Result<BackgroundJob, ScheduleError> {
    let job: BackgroundJob = serde_json::from_slice(bytes)?;

    if job.id != id || job.chat_id != chat_id {
        return Err(ScheduleError::InvalidData(
            "Background job ownership is invalid.".into(),
        ));
    }

    Ok(job)
}

fn collect_chat_dirs(root: &Path, scope: Option<&str>) -> Result<Vec<String>, ScheduleError> {
    if let Some(chat_id) = scope {
        return Ok(vec![chat_id.to_owned()]);
    }

    let mut chats = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(chat_id) = name.to_str() else {
            continue;
        };

        if entry.file_type()?.is_dir() && is_valid_id(chat_id) {
            chats.push(chat_id.to_owned());
        }
    }

    Ok(chats)
}
