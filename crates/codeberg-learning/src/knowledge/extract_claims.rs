//! Grounding validation and Markdown rendering for extracted Knowledge claims.

use std::path::Path;

use serde_json::Value;

use crate::error::LearningError;
use crate::knowledge::artifact_io::validate_slug;
use crate::knowledge::extract_prompt::{ExtractionResponse, SourceObservation};
use crate::knowledge::redact::redact_text;
use crate::knowledge::types::{KnowledgeClaim, KnowledgeEvidence, KnowledgeStatus};

/// Validates required fields on an `upsert` extraction response.
pub(crate) fn validate_upsert_fields(response: &ExtractionResponse) -> Result<(), LearningError> {
    let category = response.category.ok_or_else(|| {
        LearningError::InvalidInput("missing category in knowledge upsert".into())
    })?;

    if !category.is_source_category() {
        return Err(LearningError::InvalidInput(
            "extraction cannot write directly to procedures".into(),
        ));
    }

    let slug = response
        .slug
        .as_deref()
        .ok_or_else(|| LearningError::InvalidInput("missing slug in knowledge upsert".into()))?;
    validate_slug(slug)?;

    if response
        .title
        .as_deref()
        .is_none_or(|t| t.trim().is_empty())
    {
        return Err(LearningError::InvalidInput(
            "missing title in knowledge upsert".into(),
        ));
    }

    if response.confidence.is_none() {
        return Err(LearningError::InvalidInput(
            "missing confidence in knowledge upsert".into(),
        ));
    }

    if matches!(response.status, None | Some(KnowledgeStatus::Archived)) {
        return Err(LearningError::InvalidInput(
            "status must be active or needs_verification".into(),
        ));
    }

    Ok(())
}

/// Verifies every claim quote appears verbatim in current source observations.
pub fn validate_claims(
    raw: Option<&Value>,
    observations: &[SourceObservation],
) -> Option<Vec<KnowledgeClaim>> {
    let items = raw?.as_array()?;
    let mut claims = Vec::new();

    for value in items {
        if claims.len() >= 12 {
            break;
        }

        if let Some(claim) = validate_single_claim(value, observations) {
            claims.push(claim);
        }
    }

    (!claims.is_empty()).then_some(claims)
}

/// Renders structured claims into canonical Markdown sections matching `claims.ts`.
pub fn render_knowledge_body(claims: &[KnowledgeClaim]) -> String {
    let Some(first) = claims.first() else {
        return String::new();
    };
    let first_citations = format_citations(&first.evidence);
    let evidence_lines = claims
        .iter()
        .map(|claim| {
            let cites = format_citations(&claim.evidence);
            let quotes = claim
                .evidence
                .iter()
                .map(|ev| serde_json::to_string(&ev.quote).unwrap_or_default())
                .collect::<Vec<_>>()
                .join("; ");

            format!("- {} ({cites})\n  Source: {quotes}", claim.statement)
        })
        .collect::<Vec<_>>()
        .join("\n");

    let mut symbols = Vec::new();

    for claim in claims {
        for ev in &claim.evidence {
            if let Some(sym) = &ev.symbol {
                if !symbols.contains(sym) {
                    symbols.push(sym.clone());
                }
            }
        }
    }

    let symbols_text = if symbols.is_empty() {
        "None recorded.".to_owned()
    } else {
        symbols.join(", ")
    };

    format!(
        "## Definition\n{} ({first_citations})\n\n\
         ## Evidence\n{evidence_lines}\n\n\
         ## Exceptions/Limitations\nOnly the quoted, version-scoped claims above have been checked; other exceptions are unverified.\n\n\
         ## Relevant symbols\n{symbols_text}",
        first.statement
    )
}

fn validate_single_claim(value: &Value, obs: &[SourceObservation]) -> Option<KnowledgeClaim> {
    let statement = value.get("statement")?.as_str()?.trim();
    let evidence_items = value.get("evidence")?.as_array()?;

    if statement.is_empty() || evidence_items.is_empty() || evidence_items.len() > 8 {
        return None;
    }

    let mut evidence = Vec::with_capacity(evidence_items.len());

    for item in evidence_items {
        evidence.push(validate_evidence(item, obs)?);
    }

    Some(KnowledgeClaim {
        statement: redact_text(statement),
        evidence,
    })
}

fn validate_evidence(value: &Value, obs: &[SourceObservation]) -> Option<KnowledgeEvidence> {
    let repo = value.get("repo")?.as_str()?;
    let path = value.get("path")?.as_str()?;
    let quote = value.get("quote")?.as_str()?;

    if quote.trim().len() < 6 || quote.contains("[REDACTED]") {
        return None;
    }

    let matched = obs.iter().find(|item| {
        item.hash.is_some()
            && item.path == path
            && (item.repo == repo || repo_basename(&item.repo) == repo)
            && item
                .excerpt
                .as_deref()
                .is_some_and(|text| redact_text(text).contains(quote))
    })?;

    let excerpt = matched.excerpt.as_deref()?;
    let start_line = excerpt.find(quote).map(|offset| {
        let base = matched.excerpt_start_line.unwrap_or(1);
        base + excerpt[..offset].matches('\n').count() as u64
    });
    let end_line = start_line.map(|start| start + quote.matches('\n').count() as u64);

    Some(KnowledgeEvidence {
        repo: repo_basename(&matched.repo).to_owned(),
        path: path.to_owned(),
        quote: redact_text(quote),
        symbol: value
            .get("symbol")
            .and_then(Value::as_str)
            .map(str::to_owned),
        start_line,
        end_line,
    })
}

fn format_citations(evidence: &[KnowledgeEvidence]) -> String {
    evidence
        .iter()
        .map(|item| {
            let sym = item
                .symbol
                .as_deref()
                .map(|s| format!("#{s}"))
                .unwrap_or_default();
            let lines = match (item.start_line, item.end_line) {
                (Some(s), Some(e)) if e != s => format!(":{s}-{e}"),
                (Some(s), _) => format!(":{s}"),
                _ => String::new(),
            };

            format!("{}:{}{sym}{lines}", item.repo, item.path)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn repo_basename(repo: &str) -> &str {
    Path::new(repo)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(repo)
}
