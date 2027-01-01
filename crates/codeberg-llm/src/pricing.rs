//! Model pricing parser and USD cost estimator matching `agent/src/web/usage/`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::LlmError;
use crate::types::TokenUsage;

/// USD rates per million tokens from `models.yml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricing {
    pub input: f64,
    pub output: f64,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
}

/// Validates and parses an optional `pricing` object from `models.yml`.
pub fn parse_pricing(value: Option<&Value>, key: &str) -> Result<Option<ModelPricing>, LlmError> {
    let Some(raw) = value else {
        return Ok(None);
    };

    let Some(rates) = raw.as_object() else {
        return Err(LlmError::Configuration(format!(
            "invalid pricing for {key}"
        )));
    };

    let input = parse_required_rate(rates.get("input"), "input", key)?;
    let output = parse_required_rate(rates.get("output"), "output", key)?;
    let cache_read = parse_optional_rate(rates.get("cache_read"), "cache_read", key)?;
    let cache_write = parse_optional_rate(rates.get("cache_write"), "cache_write", key)?;

    Ok(Some(ModelPricing {
        input,
        output,
        cache_read,
        cache_write,
    }))
}

/// Estimates USD cost for reported token counts, returning `None` if pricing cannot safely apply.
pub fn estimate_cost_usd(usage: &TokenUsage, pricing: &ModelPricing) -> Option<f64> {
    if (usage.cache_read_tokens > 0 && pricing.cache_read.is_none())
        || (usage.cache_write_tokens > 0 && pricing.cache_write.is_none())
    {
        return None;
    }

    let uncached = usage
        .input_tokens
        .checked_sub(usage.cache_read_tokens)?
        .checked_sub(usage.cache_write_tokens)?;

    let total = (uncached as f64) * pricing.input
        + (usage.output_tokens as f64) * pricing.output
        + (usage.cache_read_tokens as f64) * pricing.cache_read.unwrap_or(0.0)
        + (usage.cache_write_tokens as f64) * pricing.cache_write.unwrap_or(0.0);

    Some(total / 1_000_000.0)
}

/// Estimates USD cost when individual provider token fields may be unreported (`None`).
pub fn estimate_optional_cost_usd(
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    pricing: Option<&ModelPricing>,
) -> Option<f64> {
    let pricing = pricing?;
    let input = input_tokens?;
    let output = output_tokens?;

    if (pricing.cache_read.is_some() && cache_read_tokens.is_none())
        || (pricing.cache_write.is_some() && cache_write_tokens.is_none())
    {
        return None;
    }

    let usage = TokenUsage {
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: cache_read_tokens.unwrap_or(0),
        cache_write_tokens: cache_write_tokens.unwrap_or(0),
        reasoning_tokens: 0,
    };

    estimate_cost_usd(&usage, pricing)
}

fn parse_required_rate(value: Option<&Value>, name: &str, key: &str) -> Result<f64, LlmError> {
    let Some(num) = value.and_then(Value::as_f64) else {
        return Err(LlmError::Configuration(format!(
            "invalid pricing.{name} for {key}"
        )));
    };

    if !num.is_finite() || num < 0.0 {
        return Err(LlmError::Configuration(format!(
            "invalid pricing.{name} for {key}"
        )));
    }

    Ok(num)
}

fn parse_optional_rate(
    value: Option<&Value>,
    name: &str,
    key: &str,
) -> Result<Option<f64>, LlmError> {
    match value {
        None => Ok(None),
        Some(v) => parse_required_rate(Some(v), name, key).map(Some),
    }
}
