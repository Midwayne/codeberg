use crate::workspace::Repo;
use std::path::PathBuf;
use std::{io, time::Duration};

pub struct Schedule(tokio::task::JoinHandle<()>);

impl Drop for Schedule {
    fn drop(&mut self) {
        self.0.abort()
    }
}

pub fn start(repos: &[Repo]) -> io::Result<Option<Schedule>> {
    let raw = std::env::var("CODEBERG_GIT_PULL_INTERVAL_SEC").unwrap_or_default();
    if raw.is_empty() {
        return Ok(None);
    }
    let seconds = raw
        .parse()
        .map_err(|_| io::Error::other("invalid CODEBERG_GIT_PULL_INTERVAL_SEC"))?;
    if seconds == 0 {
        return Ok(None);
    }
    let dirs: Vec<_> = match std::env::var_os("CODEBERG_GIT_DIR").filter(|s| !s.is_empty()) {
        Some(path) => vec![PathBuf::from(path)],
        None => repos.iter().map(|r| r.root.clone()).collect(),
    };
    let runtime = tokio::runtime::Handle::try_current().map_err(io::Error::other)?;
    Ok(Some(Schedule(runtime.spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            for dir in &dirs {
                if !dir.join(".git").exists() {
                    continue;
                }
                let result = tokio::process::Command::new("git")
                    .current_dir(dir)
                    .args(["pull", "--ff-only"])
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .kill_on_drop(true)
                    .status()
                    .await;
                if !result.is_ok_and(|s| s.success()) {
                    eprintln!("Git pull failed for {}", dir.display())
                }
            }
        }
    }))))
}
