//! Safe cited-file observation and git CLI helpers for Knowledge freshness checks.

use std::collections::HashSet;
use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::process::Command;

use crate::knowledge::extract_prompt::SourceObservation;
use crate::knowledge::freshness::FreshnessCheck;
use crate::knowledge::types::{KnowledgeArtifact, RepositoryVersion, SourceRef};

const MAX_EXCERPT_CHARS: usize = 12_000;

/// Safely reads repository-relative cited files, rejecting traversal and symlink escapes.
pub async fn observe_sources(
    refs: &[SourceRef],
    repos: &[RepositoryVersion],
) -> Vec<SourceObservation> {
    let mut observations = Vec::with_capacity(refs.len());

    for item in refs {
        observations.push(read_source_ref(item, repos).await);
    }

    observations
}

pub(crate) async fn diff_changed_paths(
    repo: &Path,
    from: &str,
    to: &str,
) -> Option<HashSet<String>> {
    if !is_safe_git_ref(from) || !is_safe_git_ref(to) {
        return None;
    }

    let range = format!("{from}..{to}");
    let output = git_stdout(repo, &["diff", "--name-only", &range, "--"]).await?;

    Some(parse_changed_paths(&output))
}

pub(crate) fn diff_changed_paths_sync(
    repo: &Path,
    from: &str,
    to: &str,
) -> Option<HashSet<String>> {
    if !is_safe_git_ref(from) || !is_safe_git_ref(to) {
        return None;
    }

    let range = format!("{from}..{to}");
    let output = git_stdout_sync(repo, &["diff", "--name-only", &range, "--"])?;

    Some(parse_changed_paths(&output))
}

/// Runs `git` and returns raw UTF-8 stdout whenever exit status is 0 (including empty output).
pub(crate) async fn git_stdout(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .await
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout).ok()
}

/// Runs `git` and returns trimmed stdout only when non-empty.
pub(crate) async fn git_nonempty_output(cwd: &Path, args: &[&str]) -> Option<String> {
    let text = git_stdout(cwd, args).await?;
    let trimmed = text.trim();

    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn git_stdout_sync(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout).ok()
}

fn is_safe_git_ref(reference: &str) -> bool {
    !reference.is_empty()
        && !reference.starts_with('-')
        && !reference.contains("..")
        && reference
            .bytes()
            .all(|byte| !byte.is_ascii_control() && !byte.is_ascii_whitespace())
}

fn parse_changed_paths(output: &str) -> HashSet<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn find_repo<'a>(
    repos: &'a [RepositoryVersion],
    name: &str,
) -> Option<&'a RepositoryVersion> {
    repos
        .iter()
        .find(|repo| repo.path == name || repo_basename(&repo.path) == repo_basename(name))
}

pub(crate) fn repo_basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

pub(crate) fn collect_artifact_repos(artifact: &KnowledgeArtifact) -> Vec<String> {
    let mut names = HashSet::new();

    for name in &artifact.repositories {
        names.insert(repo_basename(name).to_owned());
    }

    for name in artifact.source_commits.keys() {
        names.insert(name.clone());
    }

    if let Some(refs) = &artifact.source_refs {
        for item in refs {
            names.insert(repo_basename(&item.repo).to_owned());
        }
    }

    let mut sorted: Vec<String> = names.into_iter().collect();
    sorted.sort();
    sorted
}

pub(crate) fn fileless_user_artifact(artifact: &KnowledgeArtifact) -> bool {
    artifact.verification.as_deref() == Some("user")
        && artifact.source_refs.as_ref().is_none_or(Vec::is_empty)
}

pub(crate) fn build_freshness(
    fresh: bool,
    repos: &[RepositoryVersion],
    changed_repos: Vec<String>,
    changed_paths: Vec<String>,
) -> FreshnessCheck {
    let payload = serde_json::json!({
        "repos": repos,
        "changed_repos": changed_repos,
        "changed_paths": changed_paths,
    })
    .to_string();
    let digest = hex::encode(Sha256::digest(payload.as_bytes()));

    FreshnessCheck {
        fresh,
        revision: format!("code-{}", &digest[..24]),
        changed_repos,
        changed_paths,
    }
}

async fn read_source_ref(item: &SourceRef, repos: &[RepositoryVersion]) -> SourceObservation {
    let Some(repo) = find_repo(repos, &item.repo) else {
        return unavailable(item, None, "repository not available");
    };

    let Ok(root) = fs::canonicalize(&repo.path).await else {
        return unavailable(item, repo.commit.clone(), "repository root missing");
    };

    let rel = Path::new(&item.path);

    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return unavailable(
            item,
            repo.commit.clone(),
            "invalid repository-relative path",
        );
    }

    let Ok(actual) = fs::canonicalize(root.join(rel)).await else {
        return unavailable(item, repo.commit.clone(), "source file not found");
    };

    if !actual.starts_with(&root) {
        return unavailable(item, repo.commit.clone(), "source escapes repository root");
    }

    let Ok(text) = fs::read_to_string(&actual).await else {
        return unavailable(item, repo.commit.clone(), "source file unreadable");
    };

    let hash = hex::encode(Sha256::digest(text.as_bytes()));
    let excerpt: String = text.chars().take(MAX_EXCERPT_CHARS).collect();
    let truncated = excerpt.len() < text.len();

    SourceObservation {
        repo: repo.path.clone(),
        path: item.path.clone(),
        symbol: item.symbol.clone(),
        commit: repo.commit.clone(),
        hash: Some(hash),
        excerpt: Some(excerpt),
        excerpt_start_line: Some(1),
        truncated,
        unavailable: None,
    }
}

fn unavailable(item: &SourceRef, commit: Option<String>, msg: &str) -> SourceObservation {
    SourceObservation {
        repo: item.repo.clone(),
        path: item.path.clone(),
        symbol: item.symbol.clone(),
        commit,
        hash: None,
        excerpt: None,
        excerpt_start_line: None,
        truncated: false,
        unavailable: Some(msg.to_owned()),
    }
}
