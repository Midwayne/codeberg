//! Offline accounting comparison for a stopped, isolated usage ledger.
mod ledger;
mod summary;

use serde_json::Value;
use std::cmp::Ordering;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const KINDS: [&str; 4] = ["chat", "learning", "decisions", "browser"];
const PAGE_SIZE: usize = 25;

/// Excludes live write health, which belongs to the process serializing appends.
pub fn report(
    dir: &Path,
    start: &str,
    end: &str,
    kind: &str,
    page: u64,
    compare_models: impl Fn(&str, &str) -> Ordering,
) -> Result<Value> {
    if kind != "all" && !KINDS.contains(&kind) {
        return Err("unknown usage kind".into());
    }
    if !(1..=9_007_199_254_740_991).contains(&page) {
        return Err("invalid page number".into());
    }

    let rows = ledger::rows(dir, start, end, kind)?;
    let mut report = summary::summarize(&rows, compare_models)?;
    let offset = usize::try_from(page - 1)
        .unwrap_or(usize::MAX)
        .saturating_mul(PAGE_SIZE);

    report["start"] = start.into();
    report["end"] = end.into();
    report["page"] = page.into();
    report["pageSize"] = PAGE_SIZE.into();
    report["records"] = Value::Array(rows.into_iter().skip(offset).take(PAGE_SIZE).collect());
    Ok(report)
}
