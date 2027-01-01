use codeberg_agent::stream_v1::{
    encode_sse_events, format_sse_chunk, parse_sse_data_line, UiStreamChunk, SSE_DONE,
};
use serde_json::{json, Value};

fn assert_fixture_roundtrip(name: &str, content: &str, allow_key_reorder_lines: &[usize]) {
    let mut count = 0usize;

    for (index, line) in content.lines().enumerate() {
        let line_no = index + 1;

        if line.trim().is_empty() {
            continue;
        }

        let original_val: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("{name}:{line_no} invalid json: {e}"));
        let chunk: UiStreamChunk = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("{name}:{line_no} decode failed: {e}"));
        let reencoded = serde_json::to_string(&chunk)
            .unwrap_or_else(|e| panic!("{name}:{line_no} encode failed: {e}"));
        let roundtrip_val: Value = serde_json::from_str(&reencoded).unwrap();

        assert_eq!(
            roundtrip_val, original_val,
            "{name}:{line_no} JSON value mismatch"
        );

        if !allow_key_reorder_lines.contains(&line_no) {
            assert_eq!(reencoded, line, "{name}:{line_no} wire string mismatch");
        }

        count += 1;
    }

    assert!(count > 0, "{name} should not be empty");
}

#[test]
fn golden_demo_plain_roundtrips_byte_for_byte() {
    assert_fixture_roundtrip(
        "demo_plain.jsonl",
        include_str!("fixtures/demo_plain.jsonl"),
        &[],
    );
}

#[test]
fn golden_demo_title_roundtrips_byte_for_byte() {
    assert_fixture_roundtrip(
        "demo_title.jsonl",
        include_str!("fixtures/demo_title.jsonl"),
        &[],
    );
}

#[test]
fn golden_demo_tool_call_roundtrips_identically() {
    // Line 17 holds an object `input` whose keys are not alphabetically sorted;
    // `serde_json::Value` uses BTreeMap without workspace-wide `preserve_order`.
    assert_fixture_roundtrip(
        "demo_tool_call.jsonl",
        include_str!("fixtures/demo_tool_call.jsonl"),
        &[17],
    );
}

#[test]
fn all_supported_chunk_variants_roundtrip() {
    let chunks = vec![
        UiStreamChunk::Start {
            message_id: Some("msg-1".into()),
            message_metadata: Some(json!({ "model": "demo" })),
        },
        UiStreamChunk::StartStep,
        UiStreamChunk::ReasoningStart {
            id: "r1".into(),
            provider_metadata: Some(json!({ "sig": "abc" })),
        },
        UiStreamChunk::ReasoningDelta {
            id: "r1".into(),
            delta: "step".into(),
            provider_metadata: None,
        },
        UiStreamChunk::ReasoningEnd {
            id: "r1".into(),
            provider_metadata: None,
        },
        UiStreamChunk::TextStart {
            id: "t1".into(),
            provider_metadata: None,
        },
        UiStreamChunk::TextDelta {
            id: "t1".into(),
            delta: "hello".into(),
            provider_metadata: None,
        },
        UiStreamChunk::TextEnd {
            id: "t1".into(),
            citations: Some(json!([{ "id": "c1" }])),
            provider_metadata: None,
        },
        UiStreamChunk::ToolInputStart {
            tool_call_id: "tc1".into(),
            tool_name: "grep".into(),
            input_encoding: Some("json".into()),
            title: Some("Search".into()),
            tool_metadata: Some(json!({ "k": 1 })),
            dynamic: Some(true),
            provider_executed: Some(false),
            provider_metadata: None,
        },
        UiStreamChunk::ToolInputDelta {
            tool_call_id: "tc1".into(),
            input_text_delta: "{\"p\":".into(),
        },
        UiStreamChunk::ToolInputAvailable {
            tool_call_id: "tc1".into(),
            tool_name: "grep".into(),
            input: Value::Null,
            dynamic: Some(false),
            provider_executed: None,
            title: None,
            tool_metadata: None,
            provider_metadata: None,
        },
        UiStreamChunk::ToolInputError {
            tool_call_id: "tc2".into(),
            tool_name: "grep".into(),
            input: Some(Value::Null),
            error_text: "bad input".into(),
            dynamic: Some(true),
            provider_executed: None,
            title: None,
            tool_metadata: None,
            provider_metadata: None,
        },
        UiStreamChunk::ToolOutputAvailable {
            tool_call_id: "tc1".into(),
            output: json!({ "ok": true }),
            preliminary: Some(false),
            dynamic: None,
            provider_executed: None,
            tool_metadata: None,
            provider_metadata: None,
        },
        UiStreamChunk::ToolOutputError {
            tool_call_id: "tc2".into(),
            error_text: "failed".into(),
            dynamic: Some(true),
            provider_executed: None,
            tool_metadata: None,
            provider_metadata: None,
        },
        UiStreamChunk::ToolApprovalRequest {
            tool_call_id: "tc1".into(),
            approval_id: "ap1".into(),
            approval_descriptor: Some(json!({ "scope": "db" })),
            input_schema_input: Some(json!({ "sql": "SELECT 1" })),
            reason: Some("Confirm read".into()),
            is_automatic: Some(false),
            signature: Some(json!("sig-1")),
        },
        UiStreamChunk::ToolApprovalResponse {
            approval_id: "ap1".into(),
            approved: true,
            reason: Some("ok".into()),
            provider_executed: None,
            provider_metadata: None,
        },
        UiStreamChunk::ToolOutputDenied {
            tool_call_id: "tc1".into(),
        },
        UiStreamChunk::SourceUrl {
            source_id: "s1".into(),
            url: "https://example.com".into(),
            title: Some("Example".into()),
            provider_metadata: None,
        },
        UiStreamChunk::SourceDocument {
            source_id: "s2".into(),
            media_type: "text/plain".into(),
            title: "Doc".into(),
            filename: Some("doc.txt".into()),
            provider_metadata: None,
        },
        UiStreamChunk::File {
            url: "data:text/plain;base64,YQ==".into(),
            media_type: "text/plain".into(),
            provider_metadata: None,
        },
        UiStreamChunk::ReasoningFile {
            url: "https://example.com/r.png".into(),
            media_type: "image/png".into(),
            provider_metadata: None,
        },
        UiStreamChunk::Custom {
            kind: "trace".into(),
            provider_metadata: Some(json!({ "id": 9 })),
        },
        UiStreamChunk::SteeringMessage {
            id: Some("st1".into()),
            parts: vec![json!({ "type": "text", "text": "keep going" })],
        },
        UiStreamChunk::Data {
            kind: "task-result".into(),
            id: Some("d1".into()),
            transient: Some(true),
            data: json!({ "kind": "title", "title": "Hi" }),
        },
        UiStreamChunk::FinishStep,
        UiStreamChunk::Finish {
            finish_reason: Some("stop".into()),
            message_metadata: Some(json!({ "tokens": 42 })),
        },
        UiStreamChunk::Error {
            error_text: "provider down".into(),
        },
        UiStreamChunk::Abort {
            reason: Some("Stopped by user".into()),
        },
        UiStreamChunk::MessageMetadata {
            message_metadata: json!({ "usage": { "input": 10 } }),
        },
        UiStreamChunk::ResetStep,
    ];

    for chunk in chunks {
        let json = serde_json::to_string(&chunk).expect("serialize");
        let parsed: UiStreamChunk = serde_json::from_str(&json).expect("deserialize");

        assert_eq!(parsed, chunk);
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap()["type"],
            Value::String(chunk.wire_type())
        );
    }
}

#[test]
fn rejects_malformed_wire_chunks() {
    let bad = [
        "null",
        "{}",
        r#"{"type":"data-","data":{}}"#,
        r#"{"type":"data-progress"}"#,
        r#"{"type":"unknown-kind"}"#,
    ];

    for input in bad {
        assert!(
            serde_json::from_str::<UiStreamChunk>(input).is_err(),
            "expected error for {input}"
        );
    }
}

#[test]
fn sse_framing_and_parsing_roundtrip() {
    let chunks = [
        UiStreamChunk::Start {
            message_id: None,
            message_metadata: None,
        },
        UiStreamChunk::TextDelta {
            id: "t1".into(),
            delta: "hi".into(),
            provider_metadata: None,
        },
    ];

    let frame = format_sse_chunk(&chunks[1]).unwrap();
    assert_eq!(
        frame,
        "data: {\"type\":\"text-delta\",\"id\":\"t1\",\"delta\":\"hi\"}\n\n"
    );

    let encoded = encode_sse_events(&chunks, true).unwrap();
    assert!(encoded.ends_with(SSE_DONE));

    let mut decoded = Vec::new();
    for line in encoded.lines() {
        if let Some(chunk) = parse_sse_data_line(line).unwrap() {
            decoded.push(chunk);
        }
    }

    assert_eq!(decoded, chunks);
    assert!(parse_sse_data_line(": keep-alive").unwrap().is_none());
    assert!(parse_sse_data_line("data: [DONE]").unwrap().is_none());
}
