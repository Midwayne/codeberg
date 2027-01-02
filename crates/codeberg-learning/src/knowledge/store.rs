//! Knowledge artifact store (`<root>/knowledge/<category>/<slug>.md`) with dedup and superseding.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;

use crate::error::LearningError;
use crate::io::resolve_contained_path;
use crate::knowledge::artifact_io::{
    parse_artifact, read_text_optional, serialize_artifact, validate_slug, write_text_atomic,
};
use crate::knowledge::redact::redact_text;
use crate::knowledge::store_dedup::merge_provenance;
use crate::knowledge::store_ops::{
    invalidate_interaction_artifacts, read_interaction_revisions, supersede_similar_artifacts,
};
use crate::knowledge::types::{KnowledgeArtifact, KnowledgeCategory};

pub use crate::knowledge::store_dedup::artifact_revision;

/// File-backed store for codebase Knowledge artifacts under a project's learning directory.
#[derive(Debug, Clone)]
pub struct KnowledgeStore {
    root: PathBuf,
}

impl KnowledgeStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Saves an artifact atomically after validating its slug and redacting secrets.
    pub fn save(&self, artifact: &KnowledgeArtifact) -> Result<KnowledgeArtifact, LearningError> {
        let slug = effective_slug(artifact)?;
        let mut clean = artifact.clone();
        clean.slug = slug.clone();
        clean.title = redact_text(&clean.title);
        clean.body = redact_text(&clean.body);

        let rel = artifact_rel_path(clean.category, &slug);
        let serialized = serialize_artifact(&clean)?;
        write_text_atomic(&self.root, &rel, &serialized)?;

        Ok(clean)
    }

    /// Inserts or updates an artifact, merging provenance and optionally superseding near-duplicates.
    pub fn upsert(
        &self,
        incoming: KnowledgeArtifact,
        supersede_similar: bool,
    ) -> Result<KnowledgeArtifact, LearningError> {
        let slug = effective_slug(&incoming)?;
        let prior = self.get(incoming.category, &slug)?;
        let now = Utc::now().to_rfc3339();
        let mut merged = incoming;
        merged.slug = slug;

        if let Some(existing) = prior {
            merge_provenance(&mut merged, &existing, &now);
        } else {
            if merged.created_at.is_empty() {
                merged.created_at = now.clone();
            }

            if merged.updated_at.is_empty() {
                merged.updated_at = now.clone();
            }

            if merged.last_verified_at.is_empty() {
                merged.last_verified_at = now.clone();
            }
        }

        let saved = self.save(&merged)?;

        if supersede_similar {
            supersede_similar_artifacts(self, &saved, &now)?;
        }

        Ok(saved)
    }

    /// Loads one artifact by category and slug.
    pub fn get(
        &self,
        category: KnowledgeCategory,
        slug: &str,
    ) -> Result<Option<KnowledgeArtifact>, LearningError> {
        validate_slug(slug)?;
        let rel = artifact_rel_path(category, slug);

        let Some(raw) = read_text_optional(&self.root, &rel)? else {
            return Ok(None);
        };

        Ok(Some(parse_artifact(&raw)?))
    }

    /// Finds one artifact across all categories by its stable ID.
    pub fn get_by_id(&self, id: &str) -> Result<Option<KnowledgeArtifact>, LearningError> {
        Ok(self.list()?.into_iter().find(|artifact| artifact.id == id))
    }

    /// Lists all valid artifacts across all Knowledge categories, ignoring malformed files.
    pub fn list(&self) -> Result<Vec<KnowledgeArtifact>, LearningError> {
        let mut out = Vec::new();

        for category in KnowledgeCategory::ALL {
            out.extend(self.list_category(category)?);
        }

        Ok(out)
    }

    /// Lists all valid `.md` artifacts in a single category directory.
    pub fn list_category(
        &self,
        category: KnowledgeCategory,
    ) -> Result<Vec<KnowledgeArtifact>, LearningError> {
        let rel = PathBuf::from("knowledge").join(category.as_str());
        let dir = resolve_contained_path(&self.root, &rel)?;

        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(LearningError::Storage(err.to_string())),
        };

        let mut names = Vec::new();

        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                if name.ends_with(".md") {
                    names.push(name);
                }
            }
        }

        names.sort();
        let mut artifacts = Vec::new();

        for name in names {
            if let Ok(Some(raw)) = read_text_optional(&self.root, &rel.join(&name)) {
                if let Ok(artifact) = parse_artifact(&raw) {
                    artifacts.push(artifact);
                }
            }
        }

        Ok(artifacts)
    }

    /// Deletes one artifact file if present, returning `true` if a file was removed.
    pub fn delete(&self, category: KnowledgeCategory, slug: &str) -> Result<bool, LearningError> {
        validate_slug(slug)?;
        let rel = artifact_rel_path(category, slug);
        let target = resolve_contained_path(&self.root, &rel)?;

        match fs::remove_file(&target) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(LearningError::Storage(err.to_string())),
        }
    }

    /// Marks any active artifact referencing `interaction_id` as `needs_verification`.
    pub fn invalidate_interaction(&self, interaction_id: &str) -> Result<usize, LearningError> {
        invalidate_interaction_artifacts(self, interaction_id)
    }

    /// Reads append-only event logs to compute per-interaction source revision hashes.
    pub fn interaction_revisions(&self) -> Result<HashMap<String, String>, LearningError> {
        read_interaction_revisions(&self.root)
    }
}

fn artifact_rel_path(category: KnowledgeCategory, slug: &str) -> PathBuf {
    PathBuf::from("knowledge")
        .join(category.as_str())
        .join(format!("{slug}.md"))
}

fn effective_slug(artifact: &KnowledgeArtifact) -> Result<String, LearningError> {
    let candidate = if artifact.slug.is_empty() {
        artifact.id.as_str()
    } else {
        artifact.slug.as_str()
    };

    validate_slug(candidate)?;
    Ok(candidate.to_owned())
}
