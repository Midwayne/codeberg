use super::Result;
use crate::platform::Dir;
use crate::session_files::{directory, regular};
use serde_json::Value;
use std::cmp::Reverse;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::ops::Range;
use std::path::Path;
use time::format_description::well_known::Iso8601;
use time::Date;

fn day(input: &str) -> Result<Date> {
    let date = Date::parse(input, &Iso8601::DATE)?;
    if input.len() != 10 || date.to_string() != input {
        return Err("expected a UTC calendar date".into());
    }

    Ok(date)
}

pub(super) fn rows(dir: &Path, start: &str, end: &str, kind: &str) -> Result<Vec<Value>> {
    let start = day(start)?;
    let end = day(end)?;
    if !(1..=366).contains(&(end - start).whole_days()) {
        return Err("expected a usage window of 1 to 366 days".into());
    }

    let folder = match directory(dir) {
        Ok(folder) => folder,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };

    let from = start.midnight().assume_utc().unix_timestamp() * 1000;
    let until = end.midnight().assume_utc().unix_timestamp() * 1000;
    let mut selected = Vec::new();
    let mut date = start;

    while date < end {
        let name = format!("{:04}-{:02}.jsonl", date.year(), u8::from(date.month()));
        date = date
            .replace_day(date.month().length(date.year()))?
            .next_day()
            .unwrap_or(end);

        read_month(&folder, &name, from..until, kind, &mut selected)?;
    }

    selected.sort_by_key(|(timestamp, _)| Reverse(*timestamp));
    Ok(selected.into_iter().map(|(_, row)| row).collect())
}

fn read_month(
    folder: &Dir,
    name: &str,
    window: Range<i64>,
    kind: &str,
    selected: &mut Vec<(i64, Value)>,
) -> Result<()> {
    let file = match regular(folder, name) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };

    // Bound reads at the observed size, as the agent does for append-only ledgers.
    let length = file.metadata()?.len();
    let mut reader = BufReader::new(file.take(length));
    for line in reader.by_ref().lines() {
        let line = line?;
        if line.is_empty() {
            continue;
        }

        let row: Value = serde_json::from_str(&line)?;
        let timestamp = row["timestamp"].as_i64().ok_or("missing usage timestamp")?;
        if window.contains(&timestamp) && (kind == "all" || row["kind"] == kind) {
            selected.push((timestamp, row));
        }
    }

    if reader.into_inner().limit() != 0 {
        return Err("usage ledger truncated during read".into());
    }

    Ok(())
}
