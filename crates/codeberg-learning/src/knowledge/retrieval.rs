//! BM25 keyword and category ranking for Knowledge findings.

use std::collections::{HashMap, HashSet};

use crate::error::LearningError;
use crate::knowledge::freshness::{
    fresh_knowledge_artifacts, is_artifact_fresh, projected_knowledge_artifacts,
};
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::types::{
    strip_user_notes, KnowledgeArtifact, KnowledgeStatus, RepositoryVersion,
};
use crate::settings::LearningSettings;

pub use crate::knowledge::retrieval_format::{format_knowledge_context, format_knowledge_index};

/// Single ranked Knowledge search result.
#[derive(Debug, Clone, PartialEq)]
pub struct KnowledgeSearchHit {
    pub score: f64,
    pub artifact: KnowledgeArtifact,
}

/// Ranks artifacts using BM25 over body text and 3x-weighted title terms.
pub fn rank_knowledge(query: &str, artifacts: &[KnowledgeArtifact]) -> Vec<KnowledgeSearchHit> {
    let terms = unique_terms(query);

    if terms.is_empty() || artifacts.is_empty() {
        return Vec::new();
    }

    let docs: Vec<IndexedDoc<'_>> = artifacts.iter().map(index_artifact).collect();
    let doc_count = docs.len() as f64;
    let avg_len = docs.iter().map(|doc| doc.length as f64).sum::<f64>() / doc_count;

    let mut doc_freq: HashMap<&str, usize> = HashMap::new();

    for term in &terms {
        let count = docs
            .iter()
            .filter(|doc| doc.counts.contains_key(term.as_str()))
            .count();
        doc_freq.insert(term.as_str(), count);
    }

    docs.into_iter()
        .map(|doc| {
            let score = terms.iter().fold(0.0, |acc, term| {
                let Some(&tf_raw) = doc.counts.get(term.as_str()) else {
                    return acc;
                };

                let tf = tf_raw as f64;
                let df = *doc_freq.get(term.as_str()).unwrap_or(&0) as f64;
                let idf = (1.0 + (doc_count - df + 0.5) / (df + 0.5)).ln();
                let denom = tf + 1.2 * (0.25 + (0.75 * doc.length as f64) / avg_len.max(1.0));

                acc + (idf * tf * 2.2) / denom
            });

            KnowledgeSearchHit {
                score,
                artifact: doc.artifact.clone(),
            }
        })
        .collect()
}

/// Searches Knowledge artifacts respecting enabled categories, dreaming projections, and freshness.
///
/// Always strips unverified `user_confirmed_notes` when `include_unverified` is `false`.
pub async fn search_knowledge(
    store: &KnowledgeStore,
    repos: &[RepositoryVersion],
    query: &str,
    limit: usize,
    settings: &LearningSettings,
    include_unverified: bool,
) -> Result<Vec<KnowledgeSearchHit>, LearningError> {
    if !settings.enabled || !settings.knowledge {
        return Ok(Vec::new());
    }

    let projected = projected_knowledge_artifacts(store, repos).await?;
    let (pool, fresh_ids) = if include_unverified {
        let revisions = store.interaction_revisions()?;
        let mut ids = HashSet::new();

        for artifact in &projected {
            if is_artifact_fresh(artifact, repos, &revisions).await {
                ids.insert(artifact.id.clone());
            }
        }

        let visible = projected
            .into_iter()
            .filter(|a| a.status != KnowledgeStatus::Archived)
            .collect::<Vec<_>>();
        (visible, Some(ids))
    } else {
        let verified = fresh_knowledge_artifacts(store, &projected, repos)
            .await?
            .iter()
            .map(strip_user_notes)
            .collect();
        (verified, None)
    };

    let filtered: Vec<KnowledgeArtifact> = pool
        .into_iter()
        .filter(|artifact| artifact.category.is_enabled(&settings.categories))
        .collect();

    let nav_key = query.trim().trim_start_matches("[[").trim_end_matches("]]");
    let mut hits: Vec<KnowledgeSearchHit> = rank_knowledge(query, &filtered)
        .into_iter()
        .map(|mut hit| {
            let slug_key = format!("{}/{}", hit.artifact.category.as_str(), hit.artifact.slug);

            if nav_key == hit.artifact.id || nav_key == slug_key {
                hit.score = f64::MAX;
            }

            hit
        })
        .filter(|hit| hit.score > 0.0)
        .collect();

    hits.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.artifact.updated_at.cmp(&left.artifact.updated_at))
    });

    hits.truncate(limit.max(1));

    Ok(hits
        .into_iter()
        .map(|mut hit| {
            if let Some(ids) = &fresh_ids {
                if !ids.contains(&hit.artifact.id) && hit.artifact.status == KnowledgeStatus::Active
                {
                    hit.artifact.status = KnowledgeStatus::NeedsVerification;
                }
            } else {
                hit.artifact = strip_user_notes(&hit.artifact);
            }

            hit
        })
        .collect())
}

struct IndexedDoc<'a> {
    artifact: &'a KnowledgeArtifact,
    counts: HashMap<String, usize>,
    length: usize,
}

fn index_artifact(artifact: &KnowledgeArtifact) -> IndexedDoc<'_> {
    let clean = strip_user_notes(artifact);
    let body_terms = search_terms(&clean.body);
    let title_terms = search_terms(&clean.title);
    let mut counts: HashMap<String, usize> = HashMap::new();

    for term in &body_terms {
        *counts.entry(term.clone()).or_insert(0) += 1;
    }

    for term in &title_terms {
        *counts.entry(term.clone()).or_insert(0) += 3;
    }

    IndexedDoc {
        artifact,
        counts,
        length: body_terms.len() + title_terms.len() * 3,
    }
}

fn unique_terms(value: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for term in search_terms(value) {
        if seen.insert(term.clone()) {
            out.push(term);
        }
    }

    out
}

fn search_terms(value: &str) -> Vec<String> {
    let mut separated = String::with_capacity(value.len() + 8);
    let mut prev: Option<char> = None;

    for ch in value.chars() {
        if let Some(p) = prev {
            if (p.is_ascii_lowercase() || p.is_ascii_digit()) && ch.is_ascii_uppercase() {
                separated.push(' ');
            }
        }

        separated.push(ch.to_ascii_lowercase());
        prev = Some(ch);
    }

    separated
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|tok| tok.len() >= 2)
        .map(str::to_owned)
        .collect()
}
