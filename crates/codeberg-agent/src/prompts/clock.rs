//! Day-granularity clock block placed in the dynamic system section to preserve caches.

use std::path::Path;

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
    let tz_env = std::env::var("TZ").ok();
    let localtime_target = read_localtime_target();
    let etc_timezone = read_etc_timezone();
    let tz = resolve_local_time_zone(
        now.offset().local_minus_utc(),
        tz_env.as_deref(),
        localtime_target.as_deref(),
        etc_timezone.as_deref(),
    );

    clock_context(now, &tz)
}

/// Resolves a human-readable time zone label without emitting contradictory `"UTC"` for non-zero offsets.
pub fn resolve_local_time_zone(
    offset_seconds: i32,
    tz_env: Option<&str>,
    localtime_target: Option<&Path>,
    etc_timezone: Option<&str>,
) -> String {
    if let Some(raw) = tz_env {
        let trimmed = raw.trim().trim_start_matches(':').trim();

        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    if let Some(target) = localtime_target {
        if let Some(iana) = extract_iana_from_zoneinfo(target) {
            return iana;
        }
    }

    if let Some(raw) = etc_timezone {
        let trimmed = raw.trim();

        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    if offset_seconds == 0 {
        "UTC".to_owned()
    } else {
        "local time".to_owned()
    }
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

fn extract_iana_from_zoneinfo(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let (_, after) = text.rsplit_once("zoneinfo/")?;
    let trimmed = after
        .trim_start_matches("posix/")
        .trim_start_matches("right/")
        .trim_matches('/');

    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(unix)]
fn read_localtime_target() -> Option<std::path::PathBuf> {
    std::fs::read_link("/etc/localtime")
        .ok()
        .or_else(|| std::fs::canonicalize("/etc/localtime").ok())
}

#[cfg(not(unix))]
fn read_localtime_target() -> Option<std::path::PathBuf> {
    None
}

#[cfg(unix)]
fn read_etc_timezone() -> Option<String> {
    std::fs::read_to_string("/etc/timezone").ok()
}

#[cfg(not(unix))]
fn read_etc_timezone() -> Option<String> {
    None
}
