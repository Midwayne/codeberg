use super::*;
use sysinfo::System;

#[test]
fn history_expires_old_samples_and_bounds_rapid_refreshes() {
    let system = System::new();
    let mut history = History::default();
    history.points.push_back(json!({"timestamp":1}));
    history.sample(&system, &Value::Null);
    assert_eq!(history.points.len(), 1);

    for i in 1..=365 {
        history.sample(&system, &json!({"usedBytes":i}));
    }
    assert_eq!(history.points.len(), 360);
    assert_eq!(history.points[0]["disk"]["usedBytes"], 6);
    assert_eq!(history.current["disk"]["usedBytes"], 365);
}

#[test]
fn backward_clock_jump_keeps_only_history_up_to_the_new_sample() {
    let mut history = History::default();

    for now in [10_000, 30_000, 40_000, 20_000] {
        history.record(now, json!({"timestamp": now}), vec![]);
    }

    assert_eq!(
        history.points,
        [json!({"timestamp": 10_000}), json!({"timestamp": 20_000})]
    );
}
