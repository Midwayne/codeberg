//! JSON schemas for `ask_decision_model` inputs and structured model outputs.

use codeberg_llm::JsonSchemaFormat;
use serde_json::{json, Value};

use super::types::DecisionQuestion;

/// Returns the tool input JSON Schema exposed to the LLM for `ask_decision_model`.
pub fn ask_decision_model_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["state"],
        "properties": {
            "model": { "type": "string", "minLength": 1, "maxLength": 128 },
            "state": { "type": "string", "minLength": 1, "maxLength": 48000 },
            "files": {
                "type": "array",
                "minItems": 1,
                "maxItems": 8,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["repo", "path"],
                    "properties": {
                        "repo": { "type": "string", "minLength": 1, "maxLength": 128 },
                        "path": { "type": "string", "minLength": 1, "maxLength": 1024 },
                        "start_line": { "type": "integer", "minimum": 1 },
                        "end_line": { "type": "integer", "minimum": 1 }
                    }
                }
            },
            "questions": {
                "type": "array",
                "minItems": 1,
                "maxItems": 64,
                "items": question_schema()
            },
            "response_schema": { "type": "object" }
        }
    })
}

fn question_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["name", "type", "instructions"],
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 64 },
            "type": { "type": "string", "enum": ["predicate", "choice", "score"] },
            "instructions": { "type": "string", "minLength": 1, "maxLength": 4000 },
            "choices": {
                "type": "array",
                "minItems": 2,
                "maxItems": 64,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["value"],
                    "properties": {
                        "value": { "type": "string", "minLength": 1, "maxLength": 500 },
                        "description": { "type": "string", "minLength": 1, "maxLength": 4000 }
                    }
                }
            },
            "levels": {
                "type": "array",
                "minItems": 2,
                "maxItems": 10,
                "items": { "type": "string", "minLength": 1, "maxLength": 4000 }
            }
        }
    })
}

/// Builds the structured output `JsonSchemaFormat` sent in `ModelRequest::response_format`.
pub fn decision_output_json_schema(questions: &[DecisionQuestion]) -> JsonSchemaFormat {
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["answers"],
        "properties": {
            "answers": {
                "type": "array",
                "minItems": questions.len(),
                "maxItems": questions.len(),
                "items": {
                    "type": "object",
                    "required": ["name", "type"],
                    "properties": {
                        "name": { "type": "string" },
                        "type": { "type": "string", "enum": ["predicate", "choice", "score", "refusal"] },
                        "probability": { "type": "number", "minimum": 0, "maximum": 1 },
                        "choice": { "type": "string" },
                        "score": { "type": "number", "minimum": 0 },
                        "confidence": { "type": "number", "minimum": 0, "maximum": 1 },
                        "probabilities": {}
                    }
                }
            }
        }
    });

    JsonSchemaFormat {
        name: "decision_answers".to_owned(),
        description: Some("Bounded decision judgments keyed by question name.".to_owned()),
        schema,
    }
}
