use super::super::{LocalViewError, LocalViewResult};
use serde_json::Value;
use std::cmp::Ordering;
use std::path::Path;
use time::format_description::well_known::Iso8601;
use time::{Date, Duration, OffsetDateTime};

const USAGE_KINDS: [&str; 4] = ["chat", "learning", "decisions", "browser"];
const PAGE_SIZE: u64 = 25;
const MAX_SAFE_PAGE: u64 = 9_007_199_254_740_991;

/// Query parameters for `GET /api/settings/usage`.
#[derive(Debug, Clone, Default)]
pub struct UsageQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub kind: Option<String>,
    pub page: Option<u64>,
}

/// Resolve JSON usage summary and paginated records reusing `crate::usage::report`.
pub fn resolve_usage_report(
    usage_dir: &Path,
    query: &UsageQuery,
    failed_writes: u64,
) -> LocalViewResult<Value> {
    let (start, end, kind, page) = parse_usage_query(query)?;

    let mut report = crate::usage::report(usage_dir, &start, &end, &kind, page, compare_models)
        .map_err(|error| {
            LocalViewError::unavailable(format!("Cannot read usage report: {error}"))
        })?;

    if let Some(obj) = report.as_object_mut() {
        obj.insert("failedWrites".to_owned(), Value::from(failed_writes));
    }

    Ok(report)
}

/// Resolve CSV usage export reusing `crate::usage::report` with spreadsheet formula escaping.
pub fn resolve_usage_csv(usage_dir: &Path, query: &UsageQuery) -> LocalViewResult<String> {
    let (start, end, kind, _) = parse_usage_query(query)?;

    let first = crate::usage::report(usage_dir, &start, &end, &kind, 1, compare_models).map_err(
        |error| LocalViewError::unavailable(format!("Cannot read usage report: {error}")),
    )?;

    let total = first
        .pointer("/totals/requests")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let mut rows: Vec<Value> = first
        .get("records")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let total_pages = total.div_ceil(PAGE_SIZE);
    for page in 2..=total_pages {
        let next = crate::usage::report(usage_dir, &start, &end, &kind, page, compare_models)
            .map_err(|error| {
                LocalViewError::unavailable(format!("Cannot read usage report: {error}"))
            })?;

        if let Some(page_rows) = next.get("records").and_then(Value::as_array) {
            rows.extend(page_rows.iter().cloned());
        }
    }

    Ok(format_usage_csv(&rows))
}

fn parse_usage_query(query: &UsageQuery) -> LocalViewResult<(String, String, String, u64)> {
    let today = OffsetDateTime::now_utc().date();
    let default_start = today.replace_day(1).unwrap_or(today).to_string();
    let default_end = (today + Duration::days(1)).to_string();

    let start = query.start.clone().unwrap_or(default_start);
    let end = query.end.clone().unwrap_or(default_end);
    let page = query.page.unwrap_or(1);

    let start_date = parse_utc_date(&start);
    let end_date = parse_utc_date(&end);
    let valid_window = match (start_date, end_date) {
        (Some(s), Some(e)) => (1..=366).contains(&(e - s).whole_days()),
        _ => false,
    };

    if !valid_window || !(1..=MAX_SAFE_PAGE).contains(&page) {
        return Err(LocalViewError::bad_request(
            "Choose valid UTC dates within one year and a positive page number.",
        ));
    }

    let kind = query.kind.clone().unwrap_or_else(|| "all".to_owned());
    if kind != "all" && !USAGE_KINDS.contains(&kind.as_str()) {
        return Err(LocalViewError::bad_request(
            "Choose all, chat, learning, or decisions usage.",
        ));
    }

    Ok((start, end, kind, page))
}

fn parse_utc_date(input: &str) -> Option<Date> {
    if input.len() != 10 {
        return None;
    }

    let date = Date::parse(input, &Iso8601::DATE).ok()?;
    (date.to_string() == input).then_some(date)
}

fn format_usage_csv(rows: &[Value]) -> String {
    let header = "Date (UTC),Project,Type,Model,Model key,Input tokens,Output tokens,Cached input tokens,Cache write tokens";
    let mut lines = Vec::with_capacity(rows.len() + 2);
    lines.push(header.to_owned());

    for row in rows {
        let timestamp = row
            .get("timestamp")
            .and_then(Value::as_i64)
            .map(format_timestamp_ms)
            .unwrap_or_default();
        let project = row
            .get("projectName")
            .and_then(Value::as_str)
            .or_else(|| row.get("project").and_then(Value::as_str))
            .unwrap_or("Unassigned");

        let cells = [
            csv_cell(&timestamp),
            csv_cell(project),
            csv_cell(row.get("kind").and_then(Value::as_str).unwrap_or("")),
            csv_cell(row.get("model").and_then(Value::as_str).unwrap_or("")),
            csv_cell(row.get("key").and_then(Value::as_str).unwrap_or("")),
            csv_cell(&json_scalar_string(row.get("inputTokens"))),
            csv_cell(&json_scalar_string(row.get("outputTokens"))),
            csv_cell(&json_scalar_string(row.get("cacheReadTokens"))),
            csv_cell(&json_scalar_string(row.get("cacheWriteTokens"))),
        ];
        lines.push(cells.join(","));
    }

    lines.push(String::new());
    lines.join("\r\n")
}

fn format_timestamp_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let Ok(dt) = OffsetDateTime::from_unix_timestamp(secs) else {
        return String::new();
    };
    let date = dt.date();
    let time = dt.time();

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.year(),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
        millis
    )
}

fn json_scalar_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn csv_cell(text: &str) -> String {
    let safe = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };

    format!("\"{}\"", safe.replace('"', "\"\""))
}

fn compare_models(left: &str, right: &str) -> Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| left.cmp(right))
}
