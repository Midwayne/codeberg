//! Git revision capture, commit/path freshness verification, and dreaming projection.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::LearningError;
use crate::knowledge::dreaming::DreamingStore;
use crate::knowledge::dreaming_projection::{project_dreaming, DreamingStatus};
use crate::knowledge::freshness_source::{
    build_freshness, collect_artifact_repos, diff_changed_paths, diff_changed_paths_sync,
    fileless_user_artifact, find_repo, git_nonempty_output, repo_basename,
};
use crate::knowledge::store::{artifact_revision, KnowledgeStore};
use crate::knowledge::types::{
    strip_user_notes, KnowledgeArtifact, KnowledgeStatus, RepositoryVersion,
};

pub use crate::knowledge::freshness_source::observe_sources;

/// Result of checking whether one Knowledge artifact remains source-verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshnessCheck {
    pub fresh: bool,
    pub revision: String,
    pub changed_repos: Vec<String>,
    pub changed_paths: Vec<String>,
}

/// Captures git branch and HEAD commit for every project root directory.
pub async fn capture_repositories(roots: &[PathBuf]) -> Vec<RepositoryVersion> {
    let mut versions = Vec::with_capacity(roots.len());

    for root in roots {
        let branch = git_nonempty_output(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
        let commit = git_nonempty_output(root, &["rev-parse", "HEAD"]).await;

        versions.push(RepositoryVersion {
            path: root.to_string_lossy().into_owned(),
            branch,
            commit,
        });
    }

    versions
}

/// Builds a canonical map of repository basename to HEAD commit SHA.
pub fn capture_source_commits(repos: &[RepositoryVersion]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();

    for repo in repos {
        if let Some(commit) = &repo.commit {
            out.insert(repo_basename(&repo.path).to_owned(), commit.clone());
        }
    }

    out
}

/// Checks commit-only freshness for `artifact` against current repository HEAD commits.
pub async fn check_commit_freshness(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
) -> FreshnessCheck {
    let cited_repos = collect_artifact_repos(artifact);

    if cited_repos.is_empty() {
        let fresh = fileless_user_artifact(artifact);
        return build_freshness(fresh, repos, Vec::new(), Vec::new());
    }

    let mut changed_repos = Vec::new();
    let mut changed_paths = Vec::new();

    for name in &cited_repos {
        let Some((repo, recorded, current, refs)) = repo_diff_needed(artifact, repos, name) else {
            continue;
        };

        if refs.is_empty() {
            changed_repos.push(name.clone());
            continue;
        }

        let diff = diff_changed_paths(Path::new(&repo.path), recorded, current).await;
        record_diff_changes(name, &refs, diff, &mut changed_repos, &mut changed_paths);
    }

    record_missing_repos(artifact, repos, &cited_repos, &mut changed_repos);
    let fresh = changed_repos.is_empty() && changed_paths.is_empty();
    build_freshness(fresh, repos, changed_repos, changed_paths)
}

/// Synchronous commit-only freshness check for blocking local views.
pub fn check_commit_freshness_sync(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
) -> FreshnessCheck {
    let cited_repos = collect_artifact_repos(artifact);

    if cited_repos.is_empty() {
        let fresh = fileless_user_artifact(artifact);
        return build_freshness(fresh, repos, Vec::new(), Vec::new());
    }

    let mut changed_repos = Vec::new();
    let mut changed_paths = Vec::new();

    for name in &cited_repos {
        let Some((repo, recorded, current, refs)) = repo_diff_needed(artifact, repos, name) else {
            continue;
        };

        if refs.is_empty() {
            changed_repos.push(name.clone());
            continue;
        }

        let diff = diff_changed_paths_sync(Path::new(&repo.path), recorded, current);
        record_diff_changes(name, &refs, diff, &mut changed_repos, &mut changed_paths);
    }

    record_missing_repos(artifact, repos, &cited_repos, &mut changed_repos);
    let fresh = changed_repos.is_empty() && changed_paths.is_empty();
    build_freshness(fresh, repos, changed_repos, changed_paths)
}

/// Checks both interaction-feedback revision parity and repository commit freshness.
pub async fn is_artifact_fresh(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
    feedback_revisions: &HashMap<String, String>,
) -> bool {
    if !is_feedback_fresh(artifact, feedback_revisions) {
        return false;
    }

    check_commit_freshness(artifact, repos).await.fresh
}

/// Filters `artifacts` by feedback revision parity and commit freshness (without projecting dreaming).
pub async fn fresh_knowledge_artifacts(
    store: &KnowledgeStore,
    artifacts: &[KnowledgeArtifact],
    repos: &[RepositoryVersion],
) -> Result<Vec<KnowledgeArtifact>, LearningError> {
    let revisions = store.interaction_revisions()?;
    let mut fresh = Vec::new();

    for artifact in artifacts {
        if is_artifact_fresh(artifact, repos, &revisions).await {
            fresh.push(artifact.clone());
        }
    }

    Ok(fresh)
}

/// Applies all `applied` dreaming reports onto base knowledge artifacts using current freshness.
pub async fn projected_knowledge_artifacts(
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
) -> Result<Vec<KnowledgeArtifact>, LearningError> {
    let artifacts = store.list()?;
    project_artifacts_with_dreaming(store, &artifacts, repos).await
}

/// Projects applied dreaming reports, filters fresh artifacts, and strips unverified user notes.
pub async fn current_verified_artifacts(
    store: &KnowledgeStore,
    artifacts: &[KnowledgeArtifact],
    repos: &[RepositoryVersion],
) -> Result<Vec<KnowledgeArtifact>, LearningError> {
    let projected = project_artifacts_with_dreaming(store, artifacts, repos).await?;
    let fresh = fresh_knowledge_artifacts(store, &projected, repos).await?;

    Ok(fresh.iter().map(strip_user_notes).collect())
}

/// Checks active artifacts against `repos`, persisting `needs_verification` on stale ones.
pub async fn mark_stale_artifacts(
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
) -> Result<Vec<String>, LearningError> {
    let mut stale_ids = Vec::new();
    let now = chrono::Utc::now().to_rfc3339();

    for mut artifact in store.list()? {
        if artifact.status != KnowledgeStatus::Active {
            continue;
        }

        if !check_commit_freshness(&artifact, repos).await.fresh {
            artifact.status = KnowledgeStatus::NeedsVerification;
            artifact.updated_at = now.clone();
            store.save(&artifact)?;
            stale_ids.push(artifact.id);
        }
    }

    Ok(stale_ids)
}

async fn project_artifacts_with_dreaming(
    store: &KnowledgeStore,
    artifacts: &[KnowledgeArtifact],
    repos: &[RepositoryVersion],
) -> Result<Vec<KnowledgeArtifact>, LearningError> {
    let reports = DreamingStore::new(store.root()).list()?;

    if !reports
        .iter()
        .any(|report| report.status == DreamingStatus::Applied)
    {
        return Ok(artifacts.to_vec());
    }

    let base_fresh = fresh_knowledge_artifacts(store, artifacts, repos).await?;
    let fresh_ids: BTreeSet<String> = base_fresh.into_iter().map(|a| a.id).collect();
    let (projected, _) = project_dreaming(artifacts, &reports, &fresh_ids);

    Ok(projected)
}

fn is_feedback_fresh(
    artifact: &KnowledgeArtifact,
    feedback_revisions: &HashMap<String, String>,
) -> bool {
    if artifact.status != KnowledgeStatus::Active || artifact.source_interactions.is_empty() {
        return false;
    }

    artifact.source_interactions.iter().all(|id| {
        let recorded = artifact_revision(artifact, id);

        feedback_revisions
            .get(id)
            .is_some_and(|current| recorded.is_some_and(|rec| rec == current))
    })
}

fn repo_diff_needed<'a>(
    artifact: &'a KnowledgeArtifact,
    repos: &'a [RepositoryVersion],
    name: &str,
) -> Option<(&'a RepositoryVersion, &'a str, &'a str, Vec<&'a str>)> {
    let repo = find_repo(repos, name)?;
    let recorded = artifact.source_commits.get(name)?.as_str();
    let current = repo.commit.as_deref()?;

    if recorded == current {
        return None;
    }

    let refs: Vec<&str> = artifact
        .source_refs
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|r| repo_basename(&r.repo) == name || r.repo == repo.path)
        .map(|r| r.path.as_str())
        .collect();

    Some((repo, recorded, current, refs))
}

fn record_missing_repos(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
    cited_repos: &[String],
    changed_repos: &mut Vec<String>,
) {
    for name in cited_repos {
        let Some(repo) = find_repo(repos, name) else {
            changed_repos.push(name.clone());
            continue;
        };

        let recorded = artifact.source_commits.get(name);
        let current = repo.commit.as_deref();

        if recorded.is_none() && current.is_some() || recorded.is_some() && current.is_none() {
            changed_repos.push(name.clone());
        }
    }
}

fn record_diff_changes(
    name: &str,
    refs: &[&str],
    diff: Option<HashSet<String>>,
    changed_repos: &mut Vec<String>,
    changed_paths: &mut Vec<String>,
) {
    match diff {
        Some(diff_set) => {
            for cited in refs {
                if diff_set.contains(*cited) {
                    changed_paths.push(format!("{name}:{cited}"));
                }
            }
        }
        None => changed_repos.push(name.to_owned()),
    }
}
