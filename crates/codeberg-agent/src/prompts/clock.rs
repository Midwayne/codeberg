//! Day-granularity clock block placed in the dynamic system section to preserve caches.

use chrono::{DateTime, FixedOffset, Local};

/// Formats a day-granularity date line using the supplied clock and time zone label.
pub fn clock_context(now: DateTime<FixedOffset>, time_zone: &str) -> String {
    let date = now.format("%Y-%m-%d");
    let weekday = now.format("%A");
    let offset = now.format("%:z");

    format!(
        "Today is {date} ({weekday}) in {time_zone} (UTC{offset}). Use this date for relative times such as \"yesterday\" or \"last week\", and the offset for run_at timestamps."
    )
}

/// Formats a day-granularity date line using the local system clock and offset.
pub fn local_clock_context() -> String {
    let now = Local::now().fixed_offset();
    let tz = std::env::var("TZ")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "UTC".to_owned());

    clock_context(now, &tz)
}

/// Joins non-empty dynamic context blocks with blank lines.
pub fn join_context_blocks(blocks: &[Option<String>]) -> String {
    blocks
        .iter()
        .filter_map(|block| block.as_deref())
        .map(|block| block.trim_start_matches('\n'))
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
