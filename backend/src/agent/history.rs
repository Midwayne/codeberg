//! Incremental, session-local accounting. Never deserialize provider messages.
use crate::Result;
use serde_json::{json, Value};

struct Entry {
    prefix: String,
    total: u64,
    exchange: usize,
}

#[derive(Default)]
pub(super) struct History(Vec<Entry>);

impl History {
    pub(super) fn plan(&mut self, request: &Value) -> Result<Value> {
        let offset = request["offset"].as_u64().ok_or("missing offset")? as usize;
        if offset > self.0.len()
            || (offset > 0
                && self.0.get(offset - 1).map(|e| e.prefix.as_str()) != request["base"].as_str())
        {
            return Ok(Value::Null);
        }
        self.0.truncate(offset);
        for row in request["rows"].as_array().ok_or("missing history delta")? {
            let prefix = row["prefix"].as_str().ok_or("missing prefix")?.to_owned();
            let tokens = row["tokens"].as_u64().ok_or("missing estimate")?;
            let total = self
                .total()
                .checked_add(tokens)
                .ok_or("history too large")?;
            let exchange = if row["user"] == true {
                self.0.len()
            } else {
                self.0.last().map_or(0, |e| e.exchange)
            };
            self.0.push(Entry {
                prefix,
                total,
                exchange,
            });
        }

        let budget = request["budget"].as_u64().ok_or("invalid budget")?;
        let allowance = (budget / 4).min(15000);
        let mut split = self.0.len();
        while split > 0 {
            let previous = self.0[split - 1].exchange;
            let before = if previous == 0 {
                0
            } else {
                self.0[previous - 1].total
            };
            if split < self.0.len() && self.total() - before > allowance {
                break;
            }
            split = previous;
        }
        Ok(json!({"total":self.total(),"split":split}))
    }

    fn total(&self) -> u64 {
        self.0.last().map_or(0, |entry| entry.total)
    }
}
