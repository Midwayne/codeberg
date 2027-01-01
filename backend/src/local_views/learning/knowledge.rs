//! Read-only Knowledge views: saved codebase findings and codebase study status.

use super::super::io::{
    open_dir_nofollow, open_sub_dir_nofollow, read_bounded_in, DEFAULT_JSON_LIMIT,
};
use super::super::redact::redact_str;
use super::super::LocalViewResult;
use super::events::{interaction_revisions, read_events};
use super::{read_learning_settings, KNOWLEDGE_CATEGORIES};
use codeberg_learning::knowledge::{
    check_commit_freshness_sync, project_dreaming, DreamingStatus, DreamingStore,
    KnowledgeArtifact as CanonicalArtifact, RepositoryVersion,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

const USER_NOTES_HEADING: &str = "\n## User-confirmed notes (not source-verified)\n";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KnowledgeArtifact {
    pub id: String,
    pub category: String,
    pub title: String,
    pub body: String,
    pub status: String,
    #[serde(deserialize_with = "deserialize_confidence")]
    pub confidence: Value,
    #[serde(default)]
    pub source_interactions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revisions: Option<HashMap<String, String>>,
    #[serde(default, deserialize_with = "deserialize_source_commits")]
    pub source_commits: Value,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_confirmed_notes: Option<Vec<Value>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn deserialize_confidence<'de, D>(deserializer: D) -> Result<Value, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;

    match &value {
        Value::String(label) if matches!(label.as_str(), "low" | "medium" | "high") => Ok(value),
        Value::Number(num) if num.as_f64().is_some_and(f64::is_finite) => Ok(value),
        _ => Err(serde::de::Error::custom(
            "confidence must be low, medium, high, or a finite number",
        )),
    }
}

fn deserialize_source_commits<'de, D>(deserializer: D) -> Result<Value, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;

    match &value {
        Value::Object(_) | Value::Array(_) => Ok(value),
        _ => Err(serde::de::Error::custom(
            "source_commits must be an object map or legacy array",
        )),
    }
}

/// Read-only snapshot of saved Knowledge findings (strictly distinct from Learning datasets).
#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeFindingsView {
    pub all: Vec<KnowledgeArtifact>,
    pub fresh: Vec<KnowledgeArtifact>,
}

/// Read saved Knowledge findings across all categories with dreaming projection applied.
pub fn read_knowledge_findings(learning_root: &Path) -> LocalViewResult<KnowledgeFindingsView> {
    read_knowledge_findings_with_repos(learning_root, None)
}

/// Read saved Knowledge findings applying dreaming projection and optional repository commit freshness.
pub fn read_knowledge_findings_with_repos(
    learning_root: &Path,
    repos: Option<&[RepositoryVersion]>,
) -> LocalViewResult<KnowledgeFindingsView> {
    let base_all = load_knowledge_artifacts(learning_root)?;
    let events = read_events(learning_root)?;
    let revisions = interaction_revisions(&events);

    let all = apply_dreaming_projection(learning_root, base_all, &revisions, repos);

    let fresh = all
        .iter()
        .filter(|artifact| is_artifact_fresh(artifact, &revisions, repos))
        .map(strip_user_notes)
        .collect();

    Ok(KnowledgeFindingsView { all, fresh })
}

/// Read `codebase-learnings.json` (`GET /api/learning/codebase`), redacting any error string.
pub fn read_codebase_study_status(learning_root: &Path, available: bool) -> LocalViewResult<Value> {
    let settings = read_learning_settings(learning_root)?.settings;
    let active = settings.enabled && settings.codebase_learnings;

    let mut record = read_codebase_record(learning_root).unwrap_or_else(|| {
        json!({
            "status": "idle",
            "updated_at": "",
        })
    });

    if let Some(obj) = record.as_object_mut() {
        let status = obj.get("status").and_then(Value::as_str).unwrap_or("idle");
        let settled = if status == "studying" {
            if obj
                .get("notes")
                .and_then(Value::as_str)
                .is_some_and(|notes| !notes.is_empty())
            {
                "ready"
            } else {
                "idle"
            }
        } else {
            status
        };

        obj.insert("status".to_owned(), Value::String(settled.to_owned()));
        obj.insert("available".to_owned(), Value::Bool(available));
        obj.insert("active".to_owned(), Value::Bool(active));

        if let Some(error) = obj.get("error").and_then(Value::as_str) {
            obj.insert("error".to_owned(), Value::String(redact_str(error)));
        }
    }

    Ok(record)
}

fn apply_dreaming_projection(
    learning_root: &Path,
    artifacts: Vec<KnowledgeArtifact>,
    revisions: &HashMap<String, String>,
    repos: Option<&[RepositoryVersion]>,
) -> Vec<KnowledgeArtifact> {
    let Ok(reports) = DreamingStore::new(learning_root).list() else {
        return artifacts;
    };

    if !reports.iter().any(|r| r.status == DreamingStatus::Applied) {
        return artifacts;
    }

    let fresh_ids: BTreeSet<String> = artifacts
        .iter()
        .filter(|artifact| is_artifact_fresh(artifact, revisions, repos))
        .map(|artifact| artifact.id.clone())
        .collect();

    let mut typed = Vec::with_capacity(artifacts.len());
    let mut passthrough = Vec::new();

    for artifact in artifacts {
        if let Some(canonical) = to_canonical(&artifact) {
            typed.push(canonical);
        } else {
            passthrough.push(artifact);
        }
    }

    let (projected, _) = project_dreaming(&typed, &reports, &fresh_ids);
    let mut out: Vec<KnowledgeArtifact> = projected
        .into_iter()
        .filter_map(|item| from_canonical(&item))
        .collect();
    out.extend(passthrough);
    out.sort_by(|left, right| left.id.cmp(&right.id));
    out
}

fn is_artifact_fresh(
    artifact: &KnowledgeArtifact,
    revisions: &HashMap<String, String>,
    repos: Option<&[RepositoryVersion]>,
) -> bool {
    if !is_feedback_fresh(artifact, revisions) {
        return false;
    }

    let Some(repo_versions) = repos else {
        return true;
    };

    to_canonical(artifact)
        .is_some_and(|canonical| check_commit_freshness_sync(&canonical, repo_versions).fresh)
}

fn to_canonical(artifact: &KnowledgeArtifact) -> Option<CanonicalArtifact> {
    serde_json::to_value(artifact)
        .ok()
        .and_then(|val| serde_json::from_value(val).ok())
}

fn from_canonical(artifact: &CanonicalArtifact) -> Option<KnowledgeArtifact> {
    serde_json::to_value(artifact)
        .ok()
        .and_then(|val| serde_json::from_value(val).ok())
}

fn load_knowledge_artifacts(learning_root: &Path) -> LocalViewResult<Vec<KnowledgeArtifact>> {
    let mut artifacts = Vec::new();
    let Ok(knowledge_dir) = open_dir_nofollow(&learning_root.join("knowledge")) else {
        return Ok(artifacts);
    };

    for category in KNOWLEDGE_CATEGORIES {
        let Ok(cat_dir) = open_sub_dir_nofollow(&knowledge_dir, category) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(learning_root.join("knowledge").join(category)) else {
            continue;
        };

        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.ends_with(".md"))
            .collect();
        names.sort();

        for name in names {
            let Ok(Some(bytes)) = read_bounded_in(&cat_dir, &name, DEFAULT_JSON_LIMIT) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            if let Some(artifact) = parse_artifact(&text) {
                artifacts.push(artifact);
            }
        }
    }

    Ok(artifacts)
}

fn parse_artifact(raw: &str) -> Option<KnowledgeArtifact> {
    let rest = raw.strip_prefix("---\n")?;
    let (meta_json, body) = rest.split_once("\n---\n")?;
    let mut meta = serde_json::from_str::<Map<String, Value>>(meta_json).ok()?;
    meta.insert("body".to_owned(), Value::String(body.trim().to_owned()));

    serde_json::from_value::<KnowledgeArtifact>(Value::Object(meta)).ok()
}

fn is_feedback_fresh(artifact: &KnowledgeArtifact, revisions: &HashMap<String, String>) -> bool {
    if artifact.status != "active" || artifact.source_interactions.is_empty() {
        return false;
    }

    artifact.source_interactions.iter().all(|id| {
        let recorded = artifact
            .source_revisions
            .as_ref()
            .and_then(|map| map.get(id))
            .or_else(|| {
                (artifact.source_interactions.len() == 1)
                    .then_some(artifact.source_revision.as_ref())
                    .flatten()
            });

        revisions
            .get(id)
            .is_some_and(|current| recorded.is_some_and(|rec| rec == current))
    })
}

fn strip_user_notes(artifact: &KnowledgeArtifact) -> KnowledgeArtifact {
    let mut clean = artifact.clone();

    if clean
        .user_confirmed_notes
        .as_ref()
        .is_some_and(|notes| !notes.is_empty())
        || clean.body.contains(USER_NOTES_HEADING)
    {
        clean.user_confirmed_notes = None;
        clean.body = clean
            .body
            .split(USER_NOTES_HEADING)
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
    }

    clean
}

fn read_codebase_record(learning_root: &Path) -> Option<Value> {
    let dir = open_dir_nofollow(learning_root).ok()?;
    let bytes = read_bounded_in(&dir, "codebase-learnings.json", DEFAULT_JSON_LIMIT).ok()??;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let obj = value.as_object()?;
    let status = obj.get("status").and_then(Value::as_str)?;

    if !matches!(status, "idle" | "studying" | "ready" | "failed") {
        return None;
    }

    if obj
        .get("notes")
        .is_some_and(|n| !n.is_string() && !n.is_null())
    {
        return None;
    }

    Some(value)
}
