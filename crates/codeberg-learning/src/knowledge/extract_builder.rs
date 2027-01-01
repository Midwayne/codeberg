//! Constructs grounded `KnowledgeArtifact` records from validated extraction responses.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use chrono::Utc;

use crate::knowledge::extract_claims::render_knowledge_body;
use crate::knowledge::extract_prompt::{ExtractionInput, ExtractionResponse, SourceObservation};
use crate::knowledge::redact::redact_text;
use crate::knowledge::types::{
    stable_id, with_user_notes, KnowledgeArtifact, KnowledgeCategory, KnowledgeClaim,
    KnowledgeConfidence, KnowledgeStatus, SourceRef,
};

/// Builds a canonical `KnowledgeArtifact` preserving prior notes and capping `mostly_correct`.
pub(crate) fn build_artifact(
    input: &ExtractionInput,
    parsed: &ExtractionResponse,
    category: KnowledgeCategory,
    slug: &str,
    claims: Vec<KnowledgeClaim>,
    prior: Option<&KnowledgeArtifact>,
) -> KnowledgeArtifact {
    let now = Utc::now().to_rfc3339();
    let cited: BTreeSet<(String, String)> = claims
        .iter()
        .flat_map(|claim| {
            claim
                .evidence
                .iter()
                .map(|ev| (ev.repo.clone(), ev.path.clone()))
        })
        .collect();

    let fresh_obs: Vec<&SourceObservation> = input
        .observations
        .iter()
        .filter(|obs| {
            obs.hash.is_some() && cited.contains(&(repo_name(&obs.repo), obs.path.clone()))
        })
        .collect();

    let repositories: Vec<String> = fresh_obs
        .iter()
        .map(|obs| repo_name(&obs.repo))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let source_refs: Vec<SourceRef> = fresh_obs
        .iter()
        .map(|obs| SourceRef {
            repo: obs.repo.clone(),
            path: obs.path.clone(),
            symbol: obs.symbol.clone(),
        })
        .collect();

    let mut source_hashes = BTreeMap::new();

    for obs in &fresh_obs {
        if let Some(hash) = &obs.hash {
            source_hashes.insert(format!("{}\0{}", obs.repo, obs.path), hash.clone());
        }
    }

    let mut source_commits = BTreeMap::new();

    for repo in &input.repositories {
        if let Some(commit) = &repo.commit {
            source_commits.insert(repo_name(&repo.path), commit.clone());
        }
    }

    let raw_confidence = parsed.confidence.unwrap_or(KnowledgeConfidence::Low);
    let confidence = if input.feedback_label.as_deref() == Some("mostly_correct")
        && raw_confidence == KnowledgeConfidence::High
    {
        KnowledgeConfidence::Medium
    } else {
        raw_confidence
    };

    let mut source_revisions = HashMap::new();
    source_revisions.insert(input.interaction_id.clone(), input.source_revision.clone());

    let notes = prior.and_then(|item| item.user_confirmed_notes.clone());
    let body = with_user_notes(&render_knowledge_body(&claims), notes.as_deref());

    KnowledgeArtifact {
        id: prior
            .map(|item| item.id.clone())
            .unwrap_or_else(|| stable_id("knowledge", &[category.as_str(), slug])),
        title: redact_text(parsed.title.as_deref().unwrap_or(slug)),
        category,
        slug: slug.to_owned(),
        created_at: prior
            .map(|item| item.created_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now.clone(),
        last_verified_at: now,
        repositories,
        source_interactions: vec![input.interaction_id.clone()],
        historical_source_interactions: Vec::new(),
        source_revision: Some(input.source_revision.clone()),
        source_revisions: Some(source_revisions),
        source_commits,
        source_refs: Some(source_refs),
        source_hashes: Some(source_hashes),
        claims: Some(claims),
        related_ids: prior
            .map(|item| item.related_ids.clone())
            .unwrap_or_default(),
        merged_into: None,
        verification: None,
        user_confirmed_notes: notes,
        confidence,
        status: parsed.status.unwrap_or(KnowledgeStatus::Active),
        body,
        extra: Default::default(),
    }
}

fn repo_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_owned()
}
