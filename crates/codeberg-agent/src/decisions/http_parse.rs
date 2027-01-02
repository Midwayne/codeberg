//! Response, answer, and token-usage parsing for direct HTTP decision APIs.

use codeberg_llm::{DecisionApi, DecisionModelEntry, TokenUsage};
use serde_json::{json, Map, Value};

use super::types::{
    DecisionAnswer, DecisionError, DecisionQuestionType, DecisionRequest, DecisionResult,
};
use super::validation::validate_answer;

/// Parses a raw HTTP decision JSON body according to `model.api`.
pub(super) fn parse_http_response(
    model: &DecisionModelEntry,
    request: &DecisionRequest,
    raw: &Value,
) -> Result<DecisionResult, DecisionError> {
    let payload = match model.api {
        DecisionApi::Cloudflare => raw.get("result").and_then(Value::as_object),
        DecisionApi::OpenAi | DecisionApi::SystemOne => raw.as_object(),
    }
    .ok_or_else(|| DecisionError::InvalidResponse("Invalid decisions response".to_owned()))?;

    let usage = payload.get("usage").and_then(parse_usage);
    let answers = parse_http_answers(model.api, request, payload.get("answers"))?;

    Ok(DecisionResult { answers, usage })
}

fn parse_http_answers(
    api: DecisionApi,
    request: &DecisionRequest,
    raw_answers: Option<&Value>,
) -> Result<Vec<DecisionAnswer>, DecisionError> {
    match api {
        DecisionApi::OpenAi => parse_openai_answers(request, raw_answers),
        DecisionApi::SystemOne | DecisionApi::Cloudflare => parse_map_answers(request, raw_answers),
    }
}

fn parse_openai_answers(
    request: &DecisionRequest,
    raw_answers: Option<&Value>,
) -> Result<Vec<DecisionAnswer>, DecisionError> {
    let arr = raw_answers
        .and_then(Value::as_array)
        .ok_or_else(|| DecisionError::InvalidResponse("Missing decision answers".to_owned()))?;

    let mut out = Vec::with_capacity(request.questions.len());

    for question in &request.questions {
        let matches: Vec<&Value> = arr
            .iter()
            .filter(|entry| {
                entry.get("name").and_then(Value::as_str) == Some(question.name.as_str())
            })
            .collect();

        if matches.len() != 1 {
            return Err(DecisionError::InvalidResponse(format!(
                "Expected exactly one answer for question '{}'",
                question.name
            )));
        }

        out.push(validate_answer(question, matches[0])?);
    }

    Ok(out)
}

fn parse_map_answers(
    request: &DecisionRequest,
    raw_answers: Option<&Value>,
) -> Result<Vec<DecisionAnswer>, DecisionError> {
    let map = raw_answers
        .and_then(Value::as_object)
        .ok_or_else(|| DecisionError::InvalidResponse("Missing decision answers".to_owned()))?;

    let mut out = Vec::with_capacity(request.questions.len());

    for question in &request.questions {
        let Some(entry) = map.get(&question.name) else {
            return Err(DecisionError::InvalidResponse(format!(
                "Missing decision answer for '{}'",
                question.name
            )));
        };

        let normalized = normalize_noul_answer(question.kind, entry);
        out.push(validate_answer(question, &normalized)?);
    }

    Ok(out)
}

fn normalize_noul_answer(kind: DecisionQuestionType, entry: &Value) -> Value {
    if kind != DecisionQuestionType::Predicate {
        return entry.clone();
    }

    let Some(obj) = entry.as_object() else {
        return Value::Null;
    };

    if obj.get("type").and_then(Value::as_str) == Some("refusal") {
        return entry.clone();
    }

    if obj.get("type").and_then(Value::as_str) != Some("noul") {
        return Value::Null;
    }

    let mut mapped = Map::new();
    mapped.insert("type".to_owned(), json!("predicate"));

    if let Some(prob) = obj.get("noul") {
        mapped.insert("probability".to_owned(), prob.clone());
    }

    if let Some(conf) = obj.get("confidence") {
        mapped.insert("confidence".to_owned(), conf.clone());
    }

    Value::Object(mapped)
}

fn parse_usage(raw: &Value) -> Option<TokenUsage> {
    let obj = raw.as_object()?;
    let input_tokens = obj.get("input_tokens").and_then(Value::as_u64);
    let output_tokens = obj.get("output_tokens").and_then(Value::as_u64);
    let details = obj.get("input_tokens_details").and_then(Value::as_object);
    let cache_read = details
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_u64);
    let cache_write = details
        .and_then(|d| d.get("cache_write_tokens"))
        .and_then(Value::as_u64);

    if input_tokens.is_none()
        && output_tokens.is_none()
        && cache_read.is_none()
        && cache_write.is_none()
    {
        return None;
    }

    Some(TokenUsage {
        input_tokens: input_tokens.unwrap_or(0),
        output_tokens: output_tokens.unwrap_or(0),
        cache_read_tokens: cache_read.unwrap_or(0),
        cache_write_tokens: cache_write.unwrap_or(0),
        reasoning_tokens: 0,
    })
}
