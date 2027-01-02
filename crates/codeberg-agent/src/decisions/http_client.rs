//! Direct HTTP decision clients for OpenAI `/v1/decisions`, System One, and Cloudflare Workers AI.

use std::time::Duration;

use codeberg_llm::{DecisionApi, DecisionModelEntry};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::Client;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::http_parse::parse_http_response;
use super::types::{DecisionError, DecisionQuestionType, DecisionRequest, DecisionResult};

/// Executes one decision call directly against `model.endpoint` using `model.api` wire format.
pub(super) async fn call_http_decision(
    model: &DecisionModelEntry,
    api_key: &str,
    request: &DecisionRequest,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<DecisionResult, DecisionError> {
    if cancel.is_cancelled() {
        return Err(DecisionError::Cancelled);
    }

    let client = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(timeout)
        .build()
        .map_err(|err| DecisionError::Provider(err.to_string()))?;

    let body = build_request_body(model, request);
    let send_fut = client
        .post(&model.endpoint)
        .header(AUTHORIZATION, format!("Bearer {api_key}"))
        .header(CONTENT_TYPE, "application/json")
        .json(&body)
        .send();

    let response = await_request(send_fut, timeout, cancel).await?;
    let status = response.status();

    if !status.is_success() {
        return Err(DecisionError::Provider(format!(
            "Decisions request failed (HTTP {})",
            status.as_u16()
        )));
    }

    let raw: Value = await_request(response.json(), timeout, cancel).await?;
    parse_http_response(model, request, &raw)
}

async fn await_request<T, F>(
    future: F,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<T, DecisionError>
where
    F: std::future::Future<Output = Result<T, reqwest::Error>>,
{
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(DecisionError::Cancelled),
        timed = tokio::time::timeout(timeout, future) => match timed {
            Err(_) => Err(DecisionError::Timeout),
            Ok(Ok(value)) => Ok(value),
            Ok(Err(err)) if err.is_timeout() => Err(DecisionError::Timeout),
            Ok(Err(err)) => Err(DecisionError::Provider(err.to_string())),
        },
    }
}

pub(super) fn build_request_body(model: &DecisionModelEntry, input: &DecisionRequest) -> Value {
    match model.api {
        DecisionApi::OpenAi => build_openai_body(model, input),
        DecisionApi::SystemOne | DecisionApi::Cloudflare => build_noul_body(model, input),
    }
}

fn build_openai_body(model: &DecisionModelEntry, input: &DecisionRequest) -> Value {
    let questions: Vec<Value> = input
        .questions
        .iter()
        .map(|question| {
            let mut obj = serde_json::to_value(question)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();

            if question.kind == DecisionQuestionType::Score {
                if let Some(levels) = &question.levels {
                    let mapped: Vec<Value> = levels
                        .iter()
                        .map(|label| json!({ "label": label }))
                        .collect();
                    obj.insert("levels".to_owned(), Value::Array(mapped));
                }
            }

            Value::Object(obj)
        })
        .collect();

    let Some(evidence) = input.evidence.as_deref() else {
        return json!({
            "model": model.model,
            "input": input.state,
            "questions": questions,
        });
    };

    let digest = hex::encode(Sha256::digest(evidence.as_bytes()));
    let cache_key = format!("cberg:{}", &digest[..48]);

    json!({
        "model": model.model,
        "questions": questions,
        "input": [{
            "role": "user",
            "content": [
                {
                    "type": "input_text",
                    "text": evidence,
                    "prompt_cache_breakpoint": { "mode": "explicit" }
                },
                {
                    "type": "input_text",
                    "text": input.state
                }
            ]
        }],
        "prompt_cache_key": cache_key,
        "prompt_cache_options": { "mode": "explicit", "ttl": "30m" }
    })
}

fn build_noul_body(model: &DecisionModelEntry, input: &DecisionRequest) -> Value {
    let mut questions = Map::new();

    for question in &input.questions {
        let mut entry = Map::new();
        let kind_str = match question.kind {
            DecisionQuestionType::Predicate => "noul",
            DecisionQuestionType::Choice => "choice",
            DecisionQuestionType::Score => "score",
        };
        entry.insert("type".to_owned(), json!(kind_str));
        entry.insert("instructions".to_owned(), json!(question.instructions));

        if question.kind == DecisionQuestionType::Choice {
            if let Some(choices) = &question.choices {
                let mut criteria = Map::new();

                for choice in choices {
                    let desc = choice
                        .description
                        .as_deref()
                        .unwrap_or(choice.value.as_str());
                    criteria.insert(choice.value.clone(), json!(desc));
                }

                entry.insert("criteria".to_owned(), Value::Object(criteria));
            }
        }

        if question.kind == DecisionQuestionType::Score {
            if let Some(levels) = &question.levels {
                entry.insert("criteria".to_owned(), json!(levels));
            }
        }

        questions.insert(question.name.clone(), Value::Object(entry));
    }

    let state = match input.evidence.as_deref() {
        Some(evidence) => format!("{evidence}\n\n{}", input.state),
        None => input.state.clone(),
    };

    json!({
        "model": model.model,
        "state": state,
        "questions": Value::Object(questions),
    })
}
