//! Portable source selection, fingerprinting, procedure conversion, and pack assembly.

use std::collections::{BTreeMap, HashMap};

use chrono::Utc;
use sha2::{Digest, Sha256};

use crate::knowledge::portable_types::{
    PortableEntry, PortableKind, PortableMemoryPack, PortableNote, PortableProvenance,
    PortableSourceInfo,
};
use crate::knowledge::redact::redact_text;
use crate::knowledge::types::{
    without_user_notes, KnowledgeArtifact, KnowledgeCategory, KnowledgeStatus,
};
use crate::settings::LearningSettings;

/// Selects active, non-merged findings in enabled categories, keeping the newest per topic.
pub fn select_sources(
    artifacts: &[KnowledgeArtifact],
    settings: &LearningSettings,
) -> Vec<KnowledgeArtifact> {
    let mut by_topic: HashMap<(KnowledgeCategory, String), &KnowledgeArtifact> = HashMap::new();

    for artifact in artifacts {
        if artifact.status != KnowledgeStatus::Active
            || artifact.merged_into.is_some()
            || !artifact.category.is_enabled(&settings.categories)
        {
            continue;
        }

        let topic = if artifact.slug.is_empty() {
            artifact.title.trim().to_ascii_lowercase()
        } else {
            artifact.slug.clone()
        };
        let key = (artifact.category, topic);

        let replace = by_topic
            .get(&key)
            .is_none_or(|prev| artifact.updated_at > prev.updated_at);

        if replace {
            by_topic.insert(key, artifact);
        }
    }

    let mut selected: Vec<KnowledgeArtifact> = by_topic.into_values().cloned().collect();
    selected.sort_by(|left, right| {
        left.category
            .cmp(&right.category)
            .then_with(|| right.confidence.cmp(&left.confidence))
            .then_with(|| right.updated_at.cmp(&left.updated_at))
    });

    selected
}

/// Computes the 32-hex content fingerprint matching `agent/src/core/learning/portable/sources.ts`.
pub fn portable_fingerprint(artifact: &KnowledgeArtifact) -> String {
    let claims_json = serde_json::to_string(artifact.claims.as_deref().unwrap_or(&[]))
        .unwrap_or_else(|_| "[]".to_owned());

    let parts = [
        artifact.category.as_str(),
        artifact.title.as_str(),
        &without_user_notes(&artifact.body),
        &claims_json,
    ];

    let digest = Sha256::digest(parts.join("\0").as_bytes());
    hex::encode(digest)[..32].to_owned()
}

/// Builds current `PortableSourceInfo` for an artifact.
pub fn source_info(artifact: &KnowledgeArtifact) -> PortableSourceInfo {
    let quoted = artifact.verification.as_deref() != Some("user")
        && artifact
            .claims
            .as_ref()
            .is_some_and(|items| !items.is_empty());

    PortableSourceInfo {
        artifact_id: artifact.id.clone(),
        category: artifact.category,
        confidence: artifact.confidence,
        provenance: if quoted {
            PortableProvenance::SourceVerified
        } else {
            PortableProvenance::UserConfirmed
        },
        fingerprint: portable_fingerprint(artifact),
        updated_at: artifact.updated_at.clone(),
    }
}

/// Converts a taught `procedures` artifact into a portable entry without calling a model.
pub fn procedure_entry(artifact: &KnowledgeArtifact) -> PortableEntry {
    let body = without_user_notes(&artifact.body);
    let summary = body
        .lines()
        .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .unwrap_or("")
        .trim()
        .to_owned();

    let steps = body
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let (num, rest) = trimmed.split_once(". ")?;
            (!num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()))
                .then(|| redact_text(rest.trim()))
        })
        .collect();

    PortableEntry {
        schema_version: 1,
        kind: PortableKind::Procedure,
        title: redact_text(&artifact.title),
        summary: redact_text(&summary),
        facts: Vec::new(),
        fields: Vec::new(),
        steps,
        examples: Vec::new(),
        caveats: Vec::new(),
        source: source_info(artifact),
        written_at: Utc::now().to_rfc3339(),
    }
}

/// Pairs current findings with up-to-date portable entries and computes `pending` / `skipped`.
pub fn assemble_pack(
    sources: &[KnowledgeArtifact],
    entries: &[PortableEntry],
    notes: &[PortableNote],
    settings: &LearningSettings,
    skipped: &BTreeMap<String, String>,
) -> PortableMemoryPack {
    let by_id: HashMap<&str, &PortableEntry> = entries
        .iter()
        .map(|entry| (entry.source.artifact_id.as_str(), entry))
        .collect();

    let mut included_artifacts = Vec::new();
    let mut included_entries = Vec::new();
    let mut missing = 0usize;
    let mut set_aside = 0usize;

    for artifact in sources {
        let fp = portable_fingerprint(artifact);

        if let Some(entry) = by_id.get(artifact.id.as_str()) {
            if entry.source.fingerprint == fp {
                let mut refreshed = (*entry).clone();
                refreshed.source = source_info(artifact);
                included_entries.push(refreshed);
                included_artifacts.push(artifact);
                continue;
            }
        }

        if artifact.category == KnowledgeCategory::Procedures {
            included_entries.push(procedure_entry(artifact));
            included_artifacts.push(artifact);
            continue;
        }

        missing += 1;

        if skipped.get(&artifact.id).is_some_and(|val| val == &fp) {
            set_aside += 1;
        }
    }

    let mut shared_notes = if settings.profile && settings.portable_notes {
        notes.to_vec()
    } else {
        Vec::new()
    };
    shared_notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    PortableMemoryPack {
        schema_version: 2,
        record_type: "codeberg_portable_memory".to_owned(),
        generated_at: Utc::now().to_rfc3339(),
        repositories: newest_commits(&included_artifacts),
        entries: included_entries,
        notes: shared_notes,
        pending: missing.saturating_sub(set_aside),
        skipped: set_aside,
    }
}

fn newest_commits(artifacts: &[&KnowledgeArtifact]) -> BTreeMap<String, String> {
    let mut ordered = artifacts.to_vec();
    ordered.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));

    let mut commits = BTreeMap::new();

    for artifact in ordered {
        for (repo, commit) in &artifact.source_commits {
            commits.insert(repo.clone(), commit.clone());
        }
    }

    commits
}
