//! Trajectory extraction into `DatasetExample` candidates matching `dataset-extract.ts`.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::dataset_types::{
    Confidence, DatasetExample, DatasetKind, Provenance, RepositoryRef, EXTRACTION_VERSION,
};
use super::events::source_revision;
use super::extract_negatives::extract_negative_payloads;
use super::extract_util::{
    is_open_tool, is_retrieval_task, recorded_trajectory, unique_hits, unique_repositories,
    unique_strings, verification_tool,
};
use super::redact::redact_secrets;
use super::types::{now_rfc3339, stable_id, AttemptRecord, FeedbackRecord, ToolInvocation};

/// Extracts zero or more dataset candidates from one interaction's attempts and feedback.
pub fn extract_examples(
    interaction_id: &str,
    attempts: &[AttemptRecord],
    feedback: &[FeedbackRecord],
    grades: &HashMap<String, FeedbackRecord>,
) -> Vec<DatasetExample> {
    if attempts.is_empty() {
        return Vec::new();
    }

    let has_tool_answer = attempts
        .iter()
        .any(|att| !att.tools_invoked.is_empty() && !att.answer.trim().is_empty());

    if feedback.is_empty() && !has_tool_answer {
        return Vec::new();
    }

    let last = attempts.last().expect("checked non-empty");
    let final_att = grades
        .get(&last.attempt_id)
        .filter(|fb| fb.label == "solved")
        .map(|_| last);

    let revision = source_revision(attempts, feedback);
    let extracted_at = now_rfc3339();
    let repositories = unique_repositories(attempts);
    let trajectory = recorded_trajectory(attempts, grades);
    let verifier = verification_tool(attempts);
    let mut examples = Vec::new();

    let mut emit = |kind: DatasetKind, payload: Value, provenance: Provenance| {
        let id = stable_id(
            "example",
            &[
                interaction_id,
                &revision,
                &EXTRACTION_VERSION.to_string(),
                kind.as_str(),
            ],
        );

        examples.push(DatasetExample {
            id,
            kind,
            state: "candidate".to_owned(),
            source_interaction_id: interaction_id.to_owned(),
            extraction_version: EXTRACTION_VERSION,
            source_revision: revision.clone(),
            extracted_at: extracted_at.clone(),
            query: attempts[0].user_query.clone(),
            repositories: repositories.clone(),
            model: final_att.or(Some(last)).and_then(|a| a.model.clone()),
            tool_versions: final_att
                .or(Some(last))
                .and_then(|a| a.tool_versions.clone()),
            feedback: feedback.to_vec(),
            provenance,
            confidence: if provenance == Provenance::UserConfirmed {
                Confidence::Confirmed
            } else {
                Confidence::Unverified
            },
            payload: redact_secrets(&payload),
            review: None,
        });
    };

    if attempts.iter().any(is_retrieval_task) {
        emit_retrieval(
            attempts,
            final_att,
            &repositories,
            &trajectory,
            grades,
            verifier,
            &mut emit,
        );
    }

    if let Some(solved) = final_att.filter(|a| !a.answer.trim().is_empty()) {
        emit_successful_trajectory(attempts, solved, grades, &trajectory, &mut emit);
    }

    if let (Some(ver), Some(solved)) = (verifier, final_att) {
        emit(
            DatasetKind::Rlvr,
            json!({
                "task": attempts[0].user_query,
                "environment": repositories,
                "available_tools": unique_strings(attempts.iter().flat_map(|a| a.available_tools.clone().unwrap_or_default())),
                "observed_tools": unique_strings(attempts.iter().flat_map(|a| a.tools_invoked.iter().map(|t| t.name.clone()))),
                "verifier": {
                    "tool": ver.name,
                    "version": solved.tool_versions.as_ref().and_then(|m| m.get(&ver.name)),
                    "input": ver.input,
                    "observed_output": ver.output,
                    "status": "requires_review",
                },
                "successful_trajectory": trajectory,
                "reward_components": ["verifier_result", "tool_calls", "latency_ms"],
            }),
            Provenance::AgentInferred,
        );
    }

    examples
}

#[allow(clippy::too_many_arguments)]
fn emit_retrieval(
    attempts: &[AttemptRecord],
    final_att: Option<&AttemptRecord>,
    repositories: &[RepositoryRef],
    trajectory: &[Value],
    grades: &HashMap<String, FeedbackRecord>,
    verifier: Option<&ToolInvocation>,
    emit: &mut impl FnMut(DatasetKind, Value, Provenance),
) {
    let positives = unique_hits(
        final_att
            .map(|a| a.evidence_used.clone())
            .unwrap_or_default(),
    );
    let retrieved: Vec<_> = attempts
        .iter()
        .flat_map(|a| a.retrieved_results.iter().cloned())
        .collect();
    let opened = unique_strings(
        attempts
            .iter()
            .flat_map(|a| a.tools_invoked.iter())
            .filter(|t| is_open_tool(&t.name))
            .filter_map(|t| {
                let input = t.input.as_ref()?;
                input
                    .get("path")
                    .or_else(|| input.get("file"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }),
    );

    let provenance = if final_att.is_some() {
        Provenance::AnswerReferenced
    } else {
        Provenance::AgentInferred
    };

    emit(
        DatasetKind::Retrieval,
        json!({
            "trajectory": trajectory,
            "proposed_evidence": positives,
            "answer_referenced_retrievals": positives,
            "irrelevant_retrievals": [],
            "oracle": { "repositories": [], "files": [], "symbols": [], "dependency_path": [], "provenance": "unverified" },
            "signals": {
                "tool_calls": attempts.iter().map(|a| a.tools_invoked.len()).sum::<usize>(),
                "files_opened": opened.len(),
                "retrieved_tokens": serde_json::to_string(&retrieved).unwrap_or_default().len().div_ceil(4),
            },
        }),
        provenance,
    );

    let (hard_neg, candidates) = extract_negative_payloads(
        attempts, grades, final_att, trajectory, &positives, &retrieved,
    );

    if let Some(payload) = hard_neg {
        emit(
            DatasetKind::HardNegatives,
            payload,
            Provenance::UserConfirmed,
        );
    }

    if let Some(payload) = candidates {
        emit(
            DatasetKind::HardNegativeCandidates,
            payload,
            Provenance::AgentInferred,
        );
    }

    if final_att.is_some() && !positives.is_empty() && verifier.is_none() {
        emit(
            DatasetKind::Rlvr,
            json!({
                "task": attempts[0].user_query,
                "environment": repositories,
                "verifier": {
                    "kind": "repository_evidence",
                    "proposed_files": unique_strings(positives.iter().filter_map(|h| h.path.clone())),
                    "proposed_symbols": unique_strings(positives.iter().filter_map(|h| h.symbol.clone())),
                    "status": "requires_review",
                },
                "successful_trajectory": trajectory,
                "reward_components": ["oracle_file_hit", "oracle_symbol_hit", "dependency_path_correct", "tool_calls", "retrieved_tokens", "latency_ms"],
            }),
            Provenance::AgentInferred,
        );
    }
}

fn emit_successful_trajectory(
    attempts: &[AttemptRecord],
    final_att: &AttemptRecord,
    grades: &HashMap<String, FeedbackRecord>,
    trajectory: &[Value],
    emit: &mut impl FnMut(DatasetKind, Value, Provenance),
) {
    let context: Vec<&str> = attempts.iter().map(|a| a.user_query.as_str()).collect();

    emit(
        DatasetKind::Sft,
        json!({ "context": context, "successful_trajectory": trajectory, "answer": final_att.answer }),
        Provenance::UserConfirmed,
    );

    let rejected = attempts.iter().find(|att| {
        att.attempt_id != final_att.attempt_id
            && att.answer != final_att.answer
            && grades.get(&att.attempt_id).map_or(3, |g| g.rating) < 2
    });

    if let Some(rej) = rejected {
        emit(
            DatasetKind::Preferences,
            json!({ "context": context, "rejected": rej.answer, "chosen": final_att.answer }),
            Provenance::UserConfirmed,
        );
    }
}
