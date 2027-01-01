//! Git revision capture and commit/path freshness verification for Knowledge artifacts.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::error::LearningError;
use crate::knowledge::freshness_source::{
    build_freshness, collect_artifact_repos, diff_changed_paths, fileless_user_artifact, find_repo,
    git_output, repo_basename,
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
        let branch = git_output(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
        let commit = git_output(root, &["rev-parse", "HEAD"]).await;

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
///
/// If cited `source_refs` exist and a repository commit advanced, checks `git diff --name-only`
/// so commits touching only unrelated files keep the artifact fresh.
pub async fn check_commit_freshness(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
) -> FreshnessCheck {
    let mut changed_repos = Vec::new();
    let mut changed_paths = Vec::new();
    let cited_repos = collect_artifact_repos(artifact);

    if cited_repos.is_empty() && fileless_user_artifact(artifact) {
        return build_freshness(true, repos, changed_repos, changed_paths);
    }

    for name in &cited_repos {
        let Some(repo) = find_repo(repos, name) else {
            changed_repos.push(name.clone());
            continue;
        };

        let Some(recorded) = artifact.source_commits.get(name) else {
            if repo.commit.is_some() {
                changed_repos.push(name.clone());
            }

            continue;
        };

        let Some(current) = repo.commit.as_deref() else {
            changed_repos.push(name.clone());
            continue;
        };

        if recorded == current {
            continue;
        }

        let refs_for_repo: Vec<&str> = artifact
            .source_refs
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|r| repo_basename(&r.repo) == name.as_str() || r.repo == repo.path)
            .map(|r| r.path.as_str())
            .collect();

        if refs_for_repo.is_empty() {
            changed_repos.push(name.clone());
            continue;
        }

        match diff_changed_paths(Path::new(&repo.path), recorded, current).await {
            Some(diff_set) => {
                for cited in refs_for_repo {
                    if diff_set.contains(cited) {
                        changed_paths.push(format!("{name}:{cited}"));
                    }
                }
            }
            None => changed_repos.push(name.clone()),
        }
    }

    let fresh = changed_repos.is_empty() && changed_paths.is_empty();
    build_freshness(fresh, repos, changed_repos, changed_paths)
}

/// Checks both interaction-feedback revision parity and repository commit freshness.
pub async fn is_artifact_fresh(
    artifact: &KnowledgeArtifact,
    repos: &[RepositoryVersion],
    feedback_revisions: &HashMap<String, String>,
) -> bool {
    if artifact.status != KnowledgeStatus::Active || artifact.source_interactions.is_empty() {
        return false;
    }

    let feedback_ok = artifact.source_interactions.iter().all(|id| {
        let recorded = artifact_revision(artifact, id);

        feedback_revisions
            .get(id)
            .is_some_and(|current| recorded.is_some_and(|rec| rec == current))
    });

    if !feedback_ok {
        return false;
    }

    check_commit_freshness(artifact, repos).await.fresh
}

/// Filters fresh artifacts and strips unverified `user_confirmed_notes` from body and metadata.
pub async fn current_verified_artifacts(
    store: &KnowledgeStore,
    artifacts: &[KnowledgeArtifact],
    repos: &[RepositoryVersion],
) -> Result<Vec<KnowledgeArtifact>, LearningError> {
    let revisions = store.interaction_revisions()?;
    let mut fresh = Vec::new();

    for artifact in artifacts {
        if is_artifact_fresh(artifact, repos, &revisions).await {
            fresh.push(strip_user_notes(artifact));
        }
    }

    Ok(fresh)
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
