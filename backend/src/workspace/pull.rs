use crate::workspace::Repo;
use std::path::{Path, PathBuf};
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

    let override_dir = std::env::var_os("CODEBERG_GIT_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let dirs = pull_dirs(repos, override_dir.as_deref());

    let runtime = tokio::runtime::Handle::try_current().map_err(io::Error::other)?;

    let task = runtime.spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(seconds)).await;

            for dir in &dirs {
                if dir.join(".git").exists() {
                    pull(dir).await;
                }
            }
        }
    });

    Ok(Some(Schedule(task)))
}

/// Each project pulls its own roots. `CODEBERG_GIT_DIR` names the checkout to
/// pull instead of the root that contains it, so it affects one project only.
fn pull_dirs(repos: &[Repo], override_dir: Option<&Path>) -> Vec<PathBuf> {
    repos
        .iter()
        .map(|repo| match override_dir {
            Some(dir) if dir.starts_with(&repo.root) => dir.to_path_buf(),
            _ => repo.root.clone(),
        })
        .collect()
}

async fn pull(dir: &Path) {
    let result = tokio::process::Command::new("git")
        .current_dir(dir)
        .args(["pull", "--ff-only"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .status()
        .await;

    if !result.is_ok_and(|status| status.success()) {
        eprintln!("Git pull failed for {}", dir.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_git_dir_override_replaces_only_the_root_that_contains_it() {
        let repo = |root: &str| Repo {
            key: root.into(),
            root: root.into(),
        };
        let repos = [repo("/src/app"), repo("/src/lib")];

        let dirs = pull_dirs(&repos, Some(Path::new("/src/app/mirror")));
        assert_eq!(
            dirs,
            [PathBuf::from("/src/app/mirror"), PathBuf::from("/src/lib")]
        );

        let other = pull_dirs(&repos, Some(Path::new("/elsewhere")));
        assert_eq!(
            other,
            [PathBuf::from("/src/app"), PathBuf::from("/src/lib")]
        );
    }
}
