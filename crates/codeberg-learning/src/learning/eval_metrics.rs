//! Deterministic output scorers and summary aggregation matching `evaluation/scorers.ts`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::eval_types::{EvalScore, OutputResult, ScoreSummary, ScorerInput};

pub use super::retrieval_metrics::score_retrieval_runs;

/// Returns a skipped score record with an explanatory reason.
pub fn skipped_score(name: &str, reason: &str) -> EvalScore {
    EvalScore {
        name: name.to_owned(),
        score: None,
        metadata: Some(json!({ "reason": reason, "scorer_version": 1 })),
        error: None,
    }
}

/// Runs deterministic output scorers (`exact_match`, `valid_json`) without model calls.
pub fn deterministic_output_scorers(input: &ScorerInput) -> Vec<EvalScore> {
    vec![score_exact_match(input), score_valid_json(input)]
}

fn score_exact_match(input: &ScorerInput) -> EvalScore {
    let Some(ref expected) = input.expected else {
        return skipped_score("exact_match", "No reviewed oracle.expected");
    };

    let matched = if &input.output == expected { 1.0 } else { 0.0 };

    EvalScore {
        name: "exact_match".to_owned(),
        score: Some(matched),
        metadata: Some(json!({ "scorer_version": 1 })),
        error: None,
    }
}

fn score_valid_json(input: &ScorerInput) -> EvalScore {
    if input.output_format.as_deref() != Some("json") {
        return skipped_score("valid_json", "oracle.output_format is not json");
    }

    let is_valid = match &input.output {
        Value::String(text) => serde_json::from_str::<Value>(text).is_ok(),
        other => serde_json::to_string(other).is_ok(),
    };

    EvalScore {
        name: "valid_json".to_owned(),
        score: Some(if is_valid { 1.0 } else { 0.0 }),
        metadata: Some(json!({ "scorer_version": 1 })),
        error: None,
    }
}

/// Summarizes scored/skipped/error counts and means per scorer name.
pub fn summarize_scores(
    results: &[OutputResult],
    scorer_names: &[&str],
) -> BTreeMap<String, ScoreSummary> {
    let mut summary = BTreeMap::new();

    for &name in scorer_names {
        let mut values = Vec::new();
        let mut skipped = 0usize;
        let mut errors = 0usize;

        for result in results {
            for score in result.scores.iter().filter(|s| s.name == name) {
                if score.error.is_some() {
                    errors += 1;
                } else if let Some(val) = score.score {
                    values.push(val);
                } else {
                    skipped += 1;
                }
            }
        }

        let mean = (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64);

        summary.insert(
            name.to_owned(),
            ScoreSummary {
                mean,
                scored: values.len(),
                skipped,
                errors,
            },
        );
    }

    summary
}
