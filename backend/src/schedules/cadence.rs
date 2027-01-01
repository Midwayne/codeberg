//! Recurrence cadence, clock-jump resilience (R3-2c1), and per-chat schedule history cap.

use super::{ScheduleError, ScheduledRun, MAX_DATE_MS, MIN_REPEAT_SECONDS};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_CHAT_SCHEDULES: usize = 100;

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().min(i64::MAX as u128) as i64
        })
}

/// Computes the next recurring deadline while preserving original cadence across sleep/overdue
/// jumps (coalescing missed intervals) and backward clock jumps.
pub fn next_due_at(
    current_due_at: i64,
    every_seconds: f64,
    now_ms: i64,
) -> Result<i64, ScheduleError> {
    if !every_seconds.is_finite() || every_seconds < MIN_REPEAT_SECONDS {
        return Err(ScheduleError::InvalidInput(
            "Repeat intervals must be at least 60 seconds.".into(),
        ));
    }

    let interval_ms = (every_seconds * 1000.0).round() as i128;
    if interval_ms <= 0 {
        return Err(ScheduleError::InvalidInput(
            "Repeat intervals must be positive.".into(),
        ));
    }

    let elapsed = (now_ms as i128 - current_due_at as i128).max(0);
    let steps = (elapsed / interval_ms) + 1;
    let next = (current_due_at as i128)
        .checked_add(steps.saturating_mul(interval_ms))
        .ok_or_else(|| {
            ScheduleError::InvalidInput("Repeat interval exceeds the supported date range.".into())
        })?;

    if next > MAX_DATE_MS as i128 {
        return Err(ScheduleError::InvalidInput(
            "Repeat interval exceeds the supported date range.".into(),
        ));
    }

    Ok(next as i64)
}

/// Keeps at most 100 entries per chat by evicting oldest terminal entries without dropping active ones.
pub fn reserve_schedule(
    jobs: Vec<ScheduledRun>,
    chat_id: &str,
) -> Result<Vec<ScheduledRun>, ScheduleError> {
    let owned: Vec<&ScheduledRun> = jobs.iter().filter(|job| job.chat_id == chat_id).collect();
    if owned.len() < MAX_CHAT_SCHEDULES {
        return Ok(jobs);
    }

    let mut terminal: Vec<&ScheduledRun> = owned
        .iter()
        .copied()
        .filter(|job| !job.status.is_active())
        .collect();
    terminal.sort_by_key(|job| job.created_at);

    let evict_count = owned.len() - (MAX_CHAT_SCHEDULES - 1);
    let remove: HashSet<String> = terminal
        .into_iter()
        .take(evict_count)
        .map(|job| job.id.clone())
        .collect();

    if owned.len() - remove.len() >= MAX_CHAT_SCHEDULES {
        return Err(ScheduleError::Conflict(
            "This chat has reached its 100 active schedule limit.".into(),
        ));
    }

    Ok(jobs
        .into_iter()
        .filter(|job| !remove.contains(&job.id))
        .collect())
}
