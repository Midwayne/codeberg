//! Input validation, ISO timezone parsing, and deterministic occurrence identity.

use super::{
    now_unix_ms, scheduled_selection, ScheduleError, ScheduleInput, ScheduleOwner, ScheduleStatus,
    ScheduledRun,
};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Largest timestamp JavaScript's `Date` can represent, in milliseconds.
pub const MAX_DATE_MS: i64 = 8_640_000_000_000_000;
pub const MIN_REPEAT_SECONDS: f64 = 60.0;
pub const MAX_PROMPT_UTF16_LEN: usize = 16_000;
pub const MAX_TOOL_CALL_ID_UTF16_LEN: usize = 256;
pub const MAX_BACKGROUND_JOB_IDS: usize = 8;

static UUID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn is_valid_background_job_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

/// Deterministic per-occurrence request ID so crashes before/after admission never duplicate effects.
pub fn occurrence_request_id(job: &ScheduledRun) -> String {
    format!("{}-{}", job.id, job.occurrence)
}

/// Validates and creates a new `ScheduledRun` in the exact check order used by Node.
pub fn new_schedule(
    owner: &ScheduleOwner,
    input: &ScheduleInput,
    now_ms: i64,
) -> Result<ScheduledRun, ScheduleError> {
    if !is_valid_id(&owner.chat_id) || !is_valid_id(&owner.source_run_id) {
        return Err(ScheduleError::InvalidInput(
            "Invalid schedule owner.".into(),
        ));
    }

    let prompt_utf16 = input.prompt.encode_utf16().count();
    if input.prompt.trim().is_empty() || prompt_utf16 > MAX_PROMPT_UTF16_LEN {
        return Err(ScheduleError::InvalidInput(
            "Supply a follow-up prompt of 1–16000 characters.".into(),
        ));
    }

    let trigger_count = usize::from(input.run_at.is_some())
        + usize::from(input.delay_seconds.is_some())
        + usize::from(input.after_tool_call_id.is_some());
    if trigger_count != 1 {
        return Err(ScheduleError::InvalidInput(
            "Supply exactly one run_at, delay_seconds or after_tool_call_id.".into(),
        ));
    }

    if !valid_repeat(input) {
        return Err(ScheduleError::InvalidInput(
            "Repeat intervals must be at least 60 seconds and require a time trigger.".into(),
        ));
    }

    if !valid_background_jobs(input.background_job_ids.as_deref()) {
        return Err(ScheduleError::InvalidInput(
            "Supply up to 8 background job IDs from this chat.".into(),
        ));
    }

    let due_at = schedule_time(input, now_ms)?;

    if let (Some(every), Some(due)) = (input.every_seconds, due_at) {
        let next = (due as f64) + every * 1000.0;
        if !next.is_finite() || next > MAX_DATE_MS as f64 {
            return Err(ScheduleError::InvalidInput(
                "Repeat interval exceeds the supported date range.".into(),
            ));
        }
    }

    if !valid_tool_call_id(input.after_tool_call_id.as_deref()) {
        return Err(ScheduleError::InvalidInput(
            "Supply a valid tool call ID from this turn.".into(),
        ));
    }

    Ok(ScheduledRun {
        id: new_uuid_v4(),
        chat_id: owner.chat_id.clone(),
        source_run_id: owner.source_run_id.clone(),
        selection: scheduled_selection(owner.selection.clone()),
        prompt: input.prompt.trim().to_owned(),
        due_at,
        every_seconds: input.every_seconds,
        after_tool_call_id: input.after_tool_call_id.clone(),
        background_job_ids: input.background_job_ids.clone(),
        status: ScheduleStatus::Scheduled,
        occurrence: 0,
        created_at: now_ms,
        last_run_id: None,
        error: None,
    })
}

fn valid_repeat(input: &ScheduleInput) -> bool {
    match input.every_seconds {
        None => true,
        Some(every) => {
            every.is_finite() && every >= MIN_REPEAT_SECONDS && input.after_tool_call_id.is_none()
        }
    }
}

fn valid_background_jobs(ids: Option<&[String]>) -> bool {
    ids.is_none_or(|list| list.len() <= MAX_BACKGROUND_JOB_IDS)
}

fn valid_tool_call_id(id: Option<&str>) -> bool {
    id.is_none_or(|value| {
        !value.trim().is_empty() && value.encode_utf16().count() <= MAX_TOOL_CALL_ID_UTF16_LEN
    })
}

fn schedule_time(input: &ScheduleInput, now_ms: i64) -> Result<Option<i64>, ScheduleError> {
    if input.after_tool_call_id.is_some() {
        return Ok(None);
    }

    let due_at = if let Some(raw) = input.run_at.as_deref() {
        parse_iso_with_timezone(raw)?
    } else {
        let delay = input.delay_seconds.unwrap_or(f64::NAN);
        let computed = (now_ms as f64) + delay * 1000.0;

        if !delay.is_finite()
            || !computed.is_finite()
            || computed <= now_ms as f64
            || computed > MAX_DATE_MS as f64
        {
            return Err(ScheduleError::InvalidInput(
                "Schedule time must be in the future.".into(),
            ));
        }

        computed.ceil() as i64
    };

    if due_at <= now_ms || due_at > MAX_DATE_MS {
        return Err(ScheduleError::InvalidInput(
            "Schedule time must be in the future.".into(),
        ));
    }

    Ok(Some(due_at))
}

fn parse_iso_with_timezone(raw: &str) -> Result<i64, ScheduleError> {
    static ISO_RE: OnceLock<Regex> = OnceLock::new();
    let regex = ISO_RE.get_or_init(|| {
        Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d(?::\d\d(?:\.\d+)?)?(Z|[+-]\d\d:\d\d)$")
            .expect("valid ISO regex")
    });

    if !regex.is_match(raw) {
        return Err(ScheduleError::InvalidInput(
            "run_at must be an ISO timestamp with an explicit timezone.".into(),
        ));
    }

    // RFC 3339 requires seconds (`HH:MM:SS`), while JS ISO timestamps allow `HH:MMZ`.
    let normalized = if raw.as_bytes().get(16) == Some(&b':') {
        raw.to_owned()
    } else {
        format!("{}:00{}", &raw[..16], &raw[16..])
    };

    let parsed = OffsetDateTime::parse(&normalized, &Rfc3339)
        .map_err(|_| ScheduleError::InvalidInput("Schedule time must be in the future.".into()))?;

    i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000)
        .map_err(|_| ScheduleError::InvalidInput("Schedule time must be in the future.".into()))
}

fn new_uuid_v4() -> String {
    let mut bytes = [0u8; 16];

    if !fill_from_urandom(&mut bytes) {
        let mut hasher = Sha256::new();
        let mut sip = RandomState::new().build_hasher();
        sip.write_u64(UUID_COUNTER.fetch_add(1, Ordering::Relaxed));

        hasher.update(sip.finish().to_le_bytes());
        hasher.update(now_unix_ms().to_le_bytes());
        hasher.update(std::process::id().to_le_bytes());
        bytes.copy_from_slice(&hasher.finalize()[..16]);
    }

    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    )
}

#[cfg(unix)]
fn fill_from_urandom(buf: &mut [u8; 16]) -> bool {
    use std::io::Read;

    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(buf))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_from_urandom(_buf: &mut [u8; 16]) -> bool {
    false
}
