//! Probability distribution normalization matching `agent/src/core/decisions/distribution.ts`.

use std::collections::HashSet;

use serde_json::{json, Value};

use super::types::{
    DecisionDistributionEntry, DecisionError, DecisionQuestion, DecisionQuestionType,
};

const PROBABILITY_SUM_TOLERANCE: f64 = 0.02;

/// Normalizes OpenAI arrays and System One maps into candidate/rubric order without inventing entries.
pub fn normalize_distribution(
    question: &DecisionQuestion,
    raw: Option<&Value>,
) -> Result<Option<Vec<DecisionDistributionEntry>>, DecisionError> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(None);
    };

    if question.kind == DecisionQuestionType::Predicate {
        return Ok(None);
    }

    let expected = expected_options(question)?;
    let parsed = parse_entries(question.kind, raw)?;

    if parsed.len() != expected.len() {
        return Err(DecisionError::InvalidDistribution(question.name.clone()));
    }

    let mut seen = HashSet::new();
    let mut sum = 0.0;

    for (key, prob) in &parsed {
        if !expected.iter().any(|opt| &opt.key == key)
            || !seen.insert(key.clone())
            || !is_unit(*prob)
        {
            return Err(DecisionError::InvalidDistribution(question.name.clone()));
        }

        sum += *prob;
    }

    if (sum - 1.0).abs() > PROBABILITY_SUM_TOLERANCE {
        return Err(DecisionError::InvalidDistribution(question.name.clone()));
    }

    let mut ordered = Vec::with_capacity(expected.len());

    for opt in expected {
        let probability = parsed
            .iter()
            .find(|(k, _)| k == &opt.key)
            .map(|(_, p)| *p)
            .ok_or_else(|| DecisionError::InvalidDistribution(question.name.clone()))?;

        ordered.push(DecisionDistributionEntry {
            value: opt.value,
            probability,
            label: opt.label,
        });
    }

    Ok(Some(ordered))
}

struct ExpectedOption {
    key: String,
    value: Value,
    label: Option<String>,
}

fn expected_options(question: &DecisionQuestion) -> Result<Vec<ExpectedOption>, DecisionError> {
    match question.kind {
        DecisionQuestionType::Choice => {
            let choices = question
                .choices
                .as_ref()
                .ok_or_else(|| DecisionError::InvalidDistribution(question.name.clone()))?;

            Ok(choices
                .iter()
                .map(|c| ExpectedOption {
                    key: c.value.clone(),
                    value: json!(c.value),
                    label: None,
                })
                .collect())
        }
        DecisionQuestionType::Score => {
            let levels = question
                .levels
                .as_ref()
                .ok_or_else(|| DecisionError::InvalidDistribution(question.name.clone()))?;

            Ok(levels
                .iter()
                .enumerate()
                .map(|(idx, label)| ExpectedOption {
                    key: idx.to_string(),
                    value: json!(idx),
                    label: Some(label.clone()),
                })
                .collect())
        }
        DecisionQuestionType::Predicate => Ok(Vec::new()),
    }
}

fn parse_entries(
    kind: DecisionQuestionType,
    raw: &Value,
) -> Result<Vec<(String, f64)>, DecisionError> {
    let items: Vec<(String, Option<f64>)> = match raw {
        Value::Array(arr) => arr
            .iter()
            .map(|item| {
                let key = item
                    .get("value")
                    .and_then(|v| normalize_key(kind, v))
                    .unwrap_or_default();
                let prob = item.get("probability").and_then(Value::as_f64);
                (key, prob)
            })
            .collect(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let key = match kind {
                    DecisionQuestionType::Score => normalize_level_str(k).unwrap_or_default(),
                    DecisionQuestionType::Choice | DecisionQuestionType::Predicate => k.clone(),
                };
                (key, v.as_f64())
            })
            .collect(),
        _ => {
            return Err(DecisionError::InvalidDistribution(
                "expected array or map".to_owned(),
            ));
        }
    };

    let mut out = Vec::with_capacity(items.len());

    for (key, prob) in items {
        let Some(p) = prob else {
            return Err(DecisionError::InvalidDistribution(
                "probability must be finite".to_owned(),
            ));
        };

        out.push((key, p));
    }

    Ok(out)
}

fn normalize_key(kind: DecisionQuestionType, value: &Value) -> Option<String> {
    match kind {
        DecisionQuestionType::Score => match value {
            Value::Number(n) => n.as_u64().map(|i| i.to_string()),
            Value::String(s) => normalize_level_str(s),
            _ => None,
        },
        DecisionQuestionType::Choice | DecisionQuestionType::Predicate => {
            value.as_str().map(str::to_owned)
        }
    }
}

fn normalize_level_str(raw: &str) -> Option<String> {
    if raw == "0"
        || (!raw.starts_with('0') && !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()))
    {
        Some(raw.to_owned())
    } else {
        None
    }
}

fn is_unit(value: f64) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}
