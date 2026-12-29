#![cfg(unix)]

use codeberg_d::usage::report;
use serde_json::json;
use std::{fs, os::unix::fs::symlink};
use tempfile::tempdir;

#[test]
fn usage_rejects_damage_outside_the_window_and_linked_months() {
    let home = tempdir().unwrap();
    let path = home.path().join("2024-03.jsonl");
    let read = || report(home.path(), "2024-03-02", "2024-03-03", "all", 1, str::cmp);
    assert_eq!(read().unwrap()["records"], json!([]));

    fs::write(&path, "{\"timestamp\":0}\n{").unwrap();
    assert!(read().is_err());

    fs::rename(&path, home.path().join("other")).unwrap();
    fs::write(home.path().join("other"), "").unwrap();
    symlink("other", path).unwrap();
    assert!(read().is_err());
}

#[test]
fn usage_validates_calendar_range_kind_and_page_before_reading() {
    let dir = tempdir().unwrap();
    let read = |start, end, kind, page| report(dir.path(), start, end, kind, page, str::cmp);
    assert!(read("2024-01-01", "2025-01-01", "all", 1).is_ok());
    assert!(read("2024-01-01", "2025-01-02", "all", 1).is_err());
    assert!(read("2023-02-29", "2023-03-02", "all", 1).is_err());
    assert!(read("2024-01-01", "2024-01-01", "all", 1).is_err());
    assert!(read("2024-01-01", "2024-01-02", "unknown", 1).is_err());
    assert!(read("2024-01-01", "2024-01-02", "chat", 0).is_err());
}

#[test]
fn usage_distinguishes_unpriced_calls_from_reported_zeroes_in_the_final_month() {
    let home = tempdir().unwrap();
    let path = home.path().join("9999-12.jsonl");
    let call = json!({
        "timestamp": 253402128000000_i64,
        "model": "demo",
        "kind": "chat",
        "inputTokens": 7,
        "outputTokens": null,
        "cacheReadTokens": 0,
        "cacheWriteTokens": 1,
        "costUsd": null
    });
    fs::write(path, call.to_string()).unwrap();

    let report = report(home.path(), "9999-12-30", "9999-12-31", "chat", 2, str::cmp).unwrap();
    let totals = &report["totals"];
    assert_eq!(report["records"], json!([]));
    assert_eq!(totals["unpricedInputTokens"], 7);
    assert_eq!(totals["unreportedRequests"], 1);
    assert_eq!(totals["unreportedCacheRequests"], 0);
    assert_eq!(report["daily"][0]["date"], "9999-12-30");
}
