//! Golden fixture contract tests for captured AI SDK UI Message Stream v1 recordings.

use codeberg_agent::StreamChunkEnvelope;

fn load_fixture(raw: &str) -> Vec<StreamChunkEnvelope> {
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<StreamChunkEnvelope>(line)
                .expect("every golden fixture line must be a valid UI stream chunk")
        })
        .collect()
}

#[test]
fn demo_plain_fixture_follows_ui_stream_v1_lifecycle() {
    let chunks = load_fixture(include_str!("fixtures/demo_plain.jsonl"));

    assert_eq!(chunks.first().map(|c| c.kind.as_str()), Some("start"));
    assert_eq!(chunks.last().map(|c| c.kind.as_str()), Some("finish"));

    let types: Vec<&str> = chunks.iter().map(|c| c.kind.as_str()).collect();
    assert!(types.contains(&"start-step"));
    assert!(types.contains(&"reasoning-start"));
    assert!(types.contains(&"reasoning-delta"));
    assert!(types.contains(&"reasoning-end"));
    assert!(types.contains(&"text-start"));
    assert!(types.contains(&"text-delta"));
    assert!(types.contains(&"text-end"));
    assert!(types.contains(&"finish-step"));
}

#[test]
fn demo_tool_call_fixture_includes_tool_input_and_output_chunks() {
    let chunks = load_fixture(include_str!("fixtures/demo_tool_call.jsonl"));
    let types: Vec<&str> = chunks.iter().map(|c| c.kind.as_str()).collect();

    assert_eq!(types.first().copied(), Some("start"));
    assert_eq!(types.last().copied(), Some("finish"));
    assert!(types.contains(&"tool-input-available"));
    assert!(types.contains(&"tool-output-available"));
}

#[test]
fn demo_title_fixture_emits_data_task_result_before_finish() {
    let chunks = load_fixture(include_str!("fixtures/demo_title.jsonl"));

    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].kind, "data-task-result");
    assert_eq!(chunks[1].kind, "finish");
}
