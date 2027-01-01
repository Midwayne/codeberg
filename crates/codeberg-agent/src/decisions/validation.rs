//! Request and answer validation matching `agent/src/core/decisions/validation.ts`.

use std::collections::HashSet;

use serde_json::Value;

use super::distribution::normalize_distribution;
use super::types::{
    DecisionAnswer, DecisionError, DecisionQuestion, DecisionQuestionType, DecisionRequest,
};

const MAX_STATE_CHARS: usize = 48_000;
const MAX_REQUEST_JSON_CHARS: usize = 128_000;
const MAX_QUESTIONS: usize = 64;
const MAX_NAME_CHARS: usize = 64;
const MAX_TEXT_CHARS: usize = 4_000;
const MAX_CHOICE_VALUE_CHARS: usize = 500;
const MAX_CHOICES: usize = 64;
const MAX_LEVELS: usize = 10;

/// Validates state bounds, evidence bounds, serialized size, and question definitions.
pub fn validate_request(input: &DecisionRequest) -> Result<(), DecisionError> {
    if !is_valid_text(&input.state, MAX_STATE_CHARS) {
        return Err(DecisionError::InvalidRequest(
            "Decision state must contain 1–48000 characters".to_owned(),
        ));
    }

    if let Some(evidence) = &input.evidence {
        if !is_valid_text(evidence, MAX_STATE_CHARS)
            || input.state.chars().count() + evidence.chars().count() > MAX_STATE_CHARS
        {
            return Err(DecisionError::InvalidRequest(
                "Decision state and file evidence must fit within 48000 characters; narrow the file ranges"
                    .to_owned(),
            ));
        }
    }

    let serialized_len = serde_json::to_string(input)
        .map_err(|err| DecisionError::InvalidRequest(err.to_string()))?
        .chars()
        .count();

    if serialized_len > MAX_REQUEST_JSON_CHARS {
        return Err(DecisionError::InvalidRequest(
            "Decision request exceeds 128000 characters; batch fewer questions".to_owned(),
        ));
    }

    if input.questions.is_empty() || input.questions.len() > MAX_QUESTIONS {
        return Err(DecisionError::InvalidRequest(
            "Decisions require 1–64 questions".to_owned(),
        ));
    }

    let mut names = HashSet::with_capacity(input.questions.len());

    for question in &input.questions {
        if !is_valid_text(&question.name, MAX_NAME_CHARS) || !names.insert(question.name.as_str()) {
            return Err(DecisionError::InvalidRequest(
                "Decision question names must be nonempty and unique (max 64 characters)"
                    .to_owned(),
            ));
        }

        if !is_valid_text(&question.instructions, MAX_TEXT_CHARS) {
            return Err(DecisionError::InvalidRequest(
                "Decision instructions must contain 1–4000 characters".to_owned(),
            ));
        }

        validate_question(question)?;
    }

    Ok(())
}

fn validate_question(question: &DecisionQuestion) -> Result<(), DecisionError> {
    match question.kind {
        DecisionQuestionType::Predicate => {
            if question.choices.is_none() && question.levels.is_none() {
                return Ok(());
            }
        }
        DecisionQuestionType::Choice => {
            if question.levels.is_none() {
                if let Some(choices) = &question.choices {
                    let valid_len = (2..=MAX_CHOICES).contains(&choices.len());
                    let mut seen = HashSet::with_capacity(choices.len());
                    let all_valid = choices.iter().all(|c| {
                        is_valid_text(&c.value, MAX_CHOICE_VALUE_CHARS)
                            && c.description
                                .as_deref()
                                .is_none_or(|d| is_valid_text(d, MAX_TEXT_CHARS))
                            && seen.insert(c.value.as_str())
                    });

                    if valid_len && all_valid {
                        return Ok(());
                    }
                }
            }
        }
        DecisionQuestionType::Score => {
            if question.choices.is_none() {
                if let Some(levels) = &question.levels {
                    let valid_len = (2..=MAX_LEVELS).contains(&levels.len());
                    let all_valid = levels.iter().all(|l| is_valid_text(l, MAX_TEXT_CHARS));

                    if valid_len && all_valid {
                        return Ok(());
                    }
                }
            }
        }
    }

    Err(DecisionError::InvalidRequest(format!(
        "Invalid decision question: {}",
        question.name
    )))
}

/// Validates a single raw JSON answer against its `DecisionQuestion` definition.
pub fn validate_answer(
    question: &DecisionQuestion,
    raw: &Value,
) -> Result<DecisionAnswer, DecisionError> {
    let Some(obj) = raw.as_object() else {
        return Err(DecisionError::InvalidResponse(format!(
            "Invalid decision answer: {}",
            question.name
        )));
    };

    let answer_type = obj.get("type").and_then(Value::as_str);

    if answer_type == Some("refusal") {
        return Ok(DecisionAnswer::Refusal {
            name: question.name.clone(),
        });
    }

    let confidence = match obj.get("confidence") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let Some(c) = v.as_f64().filter(|n| is_bounded(*n, 1.0)) else {
                return Err(DecisionError::InvalidResponse(format!(
                    "Invalid confidence for decision answer: {}",
                    question.name
                )));
            };
            Some(c)
        }
    };

    let raw_probabilities = obj.get("probabilities").filter(|v| !v.is_null());
    let probabilities = normalize_distribution(question, raw_probabilities)?;

    match (question.kind, answer_type) {
        (DecisionQuestionType::Predicate, Some("predicate")) => {
            let probability = obj
                .get("probability")
                .and_then(Value::as_f64)
                .filter(|n| is_bounded(*n, 1.0))
                .ok_or_else(|| {
                    DecisionError::InvalidResponse(format!(
                        "Invalid decision answer: {}",
                        question.name
                    ))
                })?;

            Ok(DecisionAnswer::Predicate {
                name: question.name.clone(),
                probability,
                confidence,
            })
        }
        (DecisionQuestionType::Choice, Some("choice")) => {
            let choice = obj
                .get("choice")
                .and_then(Value::as_str)
                .filter(|val| {
                    question
                        .choices
                        .as_ref()
                        .is_some_and(|list| list.iter().any(|c| c.value == *val))
                })
                .ok_or_else(|| {
                    DecisionError::InvalidResponse(format!(
                        "Invalid decision answer: {}",
                        question.name
                    ))
                })?;

            Ok(DecisionAnswer::Choice {
                name: question.name.clone(),
                choice: choice.to_owned(),
                confidence,
                probabilities,
            })
        }
        (DecisionQuestionType::Score, Some("score")) => {
            let max_score = question
                .levels
                .as_ref()
                .map(|l| l.len().saturating_sub(1) as f64)
                .unwrap_or(0.0);

            let score = obj
                .get("score")
                .and_then(Value::as_f64)
                .filter(|n| is_bounded(*n, max_score))
                .ok_or_else(|| {
                    DecisionError::InvalidResponse(format!(
                        "Invalid decision answer: {}",
                        question.name
                    ))
                })?;

            Ok(DecisionAnswer::Score {
                name: question.name.clone(),
                score,
                confidence,
                probabilities,
            })
        }
        _ => Err(DecisionError::InvalidResponse(format!(
            "Invalid decision answer: {}",
            question.name
        ))),
    }
}

fn is_valid_text(value: &str, max_chars: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max_chars
}

fn is_bounded(value: f64, maximum: f64) -> bool {
    value.is_finite() && value >= 0.0 && value <= maximum
}
