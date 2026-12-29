use super::{Result, KINDS};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use time::OffsetDateTime;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Call<'a> {
    timestamp: i64,
    kind: &'a str,
    model: &'a str,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    cost_usd: Option<f64>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    requests: usize,
    input_tokens: u128,
    output_tokens: u128,
    cache_read_tokens: u128,
    cache_write_tokens: u128,
    cost_usd: f64,
    unpriced_requests: usize,
    unreported_requests: usize,
    unreported_cache_requests: usize,
    unpriced_input_tokens: u128,
    unpriced_output_tokens: u128,
    unpriced_cache_read_tokens: u128,
}

impl Totals {
    fn add(&mut self, call: &Call) -> Result<()> {
        let input = u128::from(call.input_tokens.unwrap_or_default());
        let output = u128::from(call.output_tokens.unwrap_or_default());
        let cached = u128::from(call.cache_read_tokens.unwrap_or_default());

        self.requests += 1;
        self.input_tokens += input;
        self.output_tokens += output;
        self.cache_read_tokens += cached;
        self.cache_write_tokens += u128::from(call.cache_write_tokens.unwrap_or_default());

        if call.input_tokens.is_none() || call.output_tokens.is_none() {
            self.unreported_requests += 1;
        }
        if call.cache_read_tokens.is_none() {
            self.unreported_cache_requests += 1;
        }

        if let Some(price) = call.cost_usd {
            self.cost_usd += price;
            if !self.cost_usd.is_finite() {
                return Err("usage cost overflow".into());
            }
        } else {
            self.unpriced_requests += 1;
            self.unpriced_input_tokens += input;
            self.unpriced_output_tokens += output;
            self.unpriced_cache_read_tokens += cached;
        }
        Ok(())
    }
}

fn buckets(groups: impl IntoIterator<Item = (String, Totals)>, field: &str) -> Result<Vec<Value>> {
    groups
        .into_iter()
        .map(|(key, totals)| {
            let mut value = serde_json::to_value(totals)?;
            value[field] = key.into();
            Ok(value)
        })
        .collect()
}

pub(super) fn summarize(
    rows: &[Value],
    compare_models: impl Fn(&str, &str) -> Ordering,
) -> Result<Value> {
    let mut totals = Totals::default();
    let mut kinds = BTreeMap::from(KINDS.map(|kind| (kind, Totals::default())));
    let mut daily = BTreeMap::<String, Totals>::new();
    let mut models = IndexMap::<String, Totals>::new();

    for row in rows {
        let call = Call::deserialize(row)?;
        let day = OffsetDateTime::from_unix_timestamp(call.timestamp.div_euclid(1000))?.date();
        totals.add(&call)?;
        kinds
            .get_mut(call.kind)
            .ok_or("unknown usage kind")?
            .add(&call)?;
        daily.entry(day.to_string()).or_default().add(&call)?;
        models
            .entry(call.model.to_owned())
            .or_default()
            .add(&call)?;
    }

    // Stable sorting keeps distinct but collation-equivalent labels in first-seen order.
    models.sort_by(|left, _, right, _| compare_models(left, right));

    let mut report = Value::Object(Default::default());
    report["kinds"] = serde_json::to_value(kinds)?;
    report["daily"] = Value::Array(buckets(daily, "date")?);
    report["models"] = Value::Array(buckets(models, "model")?);
    report["totals"] = serde_json::to_value(totals)?;
    Ok(report)
}
