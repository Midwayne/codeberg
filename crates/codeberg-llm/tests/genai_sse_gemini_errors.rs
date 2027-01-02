mod common;

use std::time::Duration;

use axum::http::StatusCode;
use codeberg_llm::{
    AdapterPreference, ContentBlock, FinishReason, GenaiProvider, LlmError, LlmProvider, Message,
    ModelEvent, ModelRequest, ModelTarget, ToolDefinition,
};
use common::{spawn_mock_server, MockReply};
use futures::StreamExt;
use serde_json::json;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn gemini_sse_preserves_thought_signature_across_tool_turns() {
    let turn1_sse = vec![
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ponder\",\"thought\":true,\"thoughtSignature\":\"gem-sig-1\"},{\"functionCall\":{\"name\":\"grep\",\"args\":{\"pattern\":\"foo\"}},\"thoughtSignature\":\"gem-sig-call\"}],\"role\":\"model\"},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":30,\"candidatesTokenCount\":10,\"thoughtsTokenCount\":5}}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Found foo.\"}],\"role\":\"model\"},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":40,\"candidatesTokenCount\":6}}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("google", "gemini-2.5-pro");
    target.base_url = Some(format!("{base}/v1beta"));
    target.api_key = Some("test-gemini-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("Find foo")],
        tools: vec![ToolDefinition {
            name: "grep".to_owned(),
            description: Some("Search".to_owned()),
            input_schema: json!({ "type": "object", "properties": { "pattern": { "type": "string" } } }),
            cache_control: None,
            strict: None,
        }],
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let provider = GenaiProvider::new();
    let res1 = provider
        .generate(req.clone(), CancellationToken::new())
        .await
        .unwrap();

    let call_id = res1
        .content
        .iter()
        .find_map(|b| match b {
            ContentBlock::ToolCall {
                id,
                thought_signatures,
                ..
            } => {
                assert!(thought_signatures.contains(&"gem-sig-call".to_owned()));
                Some(id.clone())
            }
            _ => None,
        })
        .unwrap();

    let usage1 = res1.usage.unwrap();
    assert_eq!(usage1.input_tokens, 30);
    assert_eq!(usage1.output_tokens, 15);
    assert_eq!(usage1.reasoning_tokens, 5);

    req.messages.push(Message::assistant(res1.content));
    req.messages.push(Message::tool_result(
        call_id,
        Some("grep".to_owned()),
        json!({ "matches": ["a.rs:1"] }),
        false,
    ));

    let res2 = provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(res2.finish_reason, FinishReason::Stop);

    let reqs = captured.lock().unwrap();
    assert_eq!(
        reqs[0].path_and_query,
        "/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
    );
    assert_eq!(reqs[0].headers["x-goog-api-key"], "test-gemini-key");

    let turn2_body = reqs[1].body.to_string();
    assert!(turn2_body.contains("gem-sig-call"));
}

#[tokio::test]
async fn gemini_preserves_multiple_distinct_signatures_without_concatenation_or_text_interleaving()
{
    let turn1_sse = vec![
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hello \"}],\"role\":\"model\"}}]}\n\n".to_owned(),
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"world\",\"thoughtSignature\":\"gem-sig-a\"}],\"role\":\"model\"}}]}\n\n".to_owned(),
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"!\",\"thoughtSignature\":\"gem-sig-b\"}],\"role\":\"model\"},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":10,\"candidatesTokenCount\":4}}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Next\"}],\"role\":\"model\"},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":15,\"candidatesTokenCount\":2}}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("google", "gemini-2.5-pro");
    target.base_url = Some(format!("{base}/v1beta"));
    target.api_key = Some("test-gemini-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("Greet")],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let provider = GenaiProvider::new();
    let mut stream = provider
        .stream(req.clone(), CancellationToken::new())
        .await
        .unwrap();
    let mut events = Vec::new();

    while let Some(item) = stream.next().await {
        events.push(item.unwrap());
    }

    let text_start_pos = events
        .iter()
        .position(|ev| matches!(ev, ModelEvent::TextStart { .. }))
        .unwrap();
    let text_end_pos = events
        .iter()
        .position(|ev| matches!(ev, ModelEvent::TextEnd { .. }))
        .unwrap();
    assert!(
        !events[text_start_pos..text_end_pos]
            .iter()
            .any(|ev| matches!(
                ev,
                ModelEvent::ReasoningStart { .. } | ModelEvent::ReasoningEnd { .. }
            )),
        "mid-text thought signatures must not interleave reasoning frames inside open text"
    );

    let sigs: Vec<&str> = events
        .iter()
        .filter_map(|ev| match ev {
            ModelEvent::ReasoningEnd {
                signature: Some(sig),
                ..
            } => Some(sig.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(sigs, vec!["gem-sig-a", "gem-sig-b"]);

    req.messages.push(Message::assistant(vec![
        ContentBlock::Text {
            text: "Hello world!".to_owned(),
        },
        ContentBlock::Reasoning {
            text: String::new(),
            signature: Some("gem-sig-a".to_owned()),
        },
        ContentBlock::Reasoning {
            text: String::new(),
            signature: Some("gem-sig-b".to_owned()),
        },
    ]));
    req.messages.push(Message::user_text("Continue"));

    provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();

    let reqs = captured.lock().unwrap();
    let turn2_body = reqs[1].body.to_string();
    assert!(turn2_body.contains("gem-sig-b"));
    assert!(!turn2_body.contains("gem-sig-agem-sig-b"));
}

#[tokio::test]
async fn custom_openai_compatible_preserves_base_url_prefix_and_headers() {
    let sse = vec![
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n".to_owned(),
        "data: [DONE]\n\n".to_owned(),
    ];
    let (base, captured) = spawn_mock_server(vec![MockReply::sse(sse)]).await;

    let mut target = ModelTarget::new("custom-gw", "acme-model");
    target.adapter = Some(AdapterPreference::OpenAiCompatible);
    target.base_url = Some(format!("{base}/compat/v1"));
    target.api_key = Some("gw-key".to_owned());
    target
        .headers
        .insert("X-Org-Id".to_owned(), "org-42".to_owned());
    target
        .headers
        .insert("HTTP-Referer".to_owned(), "https://example.test".to_owned());

    let req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("ping")],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let res = GenaiProvider::new()
        .generate(req, CancellationToken::new())
        .await
        .unwrap();
    assert!(matches!(&res.content[0], ContentBlock::Text { text } if text == "ok"));

    let reqs = captured.lock().unwrap();
    assert_eq!(reqs[0].path_and_query, "/compat/v1/chat/completions");
    assert_eq!(reqs[0].headers["authorization"], "Bearer gw-key");
    assert_eq!(reqs[0].headers["x-org-id"], "org-42");
    assert_eq!(reqs[0].headers["http-referer"], "https://example.test");
}

#[tokio::test]
async fn http_errors_are_classified_and_scrub_secrets() {
    let (base, _) = spawn_mock_server(vec![
        MockReply::json_error(
            StatusCode::TOO_MANY_REQUESTS,
            r#"{"error":"rate limit for sk-proj-supersecret999"}"#.to_owned(),
            vec![("retry-after-ms".to_owned(), "1500".to_owned())],
        ),
        MockReply::json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            r#"{"error":"upstream Bearer leaked_token_xyz failed"}"#.to_owned(),
            Vec::new(),
        ),
    ])
    .await;

    let provider = GenaiProvider::new();

    let mut target = ModelTarget::new("openai", "gpt-4o");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("sk-proj-supersecret999".to_owned());

    let req = ModelRequest {
        target: target.clone(),
        system: Vec::new(),
        messages: vec![Message::user_text("hi")],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let err_429 = provider
        .generate(req.clone(), CancellationToken::new())
        .await
        .unwrap_err();
    match err_429 {
        LlmError::RateLimited {
            message,
            retry_after_ms,
        } => {
            assert_eq!(retry_after_ms, Some(1_500));
            assert!(!message.contains("sk-proj-supersecret999"));
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }

    let err_500 = provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap_err();
    match err_500 {
        LlmError::Provider { code, message } => {
            assert_eq!(code, Some(500));
            assert!(!message.contains("leaked_token_xyz"));
        }
        other => panic!("expected Provider(500), got {other:?}"),
    }
}

#[tokio::test]
async fn mid_stream_cancellation_stops_stalled_sse_promptly() {
    let mut reply = MockReply::sse(vec![
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"part1\"}}]}\n\n"
            .to_owned(),
    ]);
    reply.stall_after_chunks = true;

    let (base, _) = spawn_mock_server(vec![reply]).await;

    let mut target = ModelTarget::new("openai", "gpt-4o");
    target.adapter = Some(AdapterPreference::OpenAi);
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("k".to_owned());

    let req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("stream")],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let cancel = CancellationToken::new();
    let mut stream = GenaiProvider::new()
        .stream(req, cancel.clone())
        .await
        .unwrap();

    assert!(matches!(
        stream.next().await,
        Some(Ok(ModelEvent::TextStart { .. }))
    ));
    assert!(matches!(
        stream.next().await,
        Some(Ok(ModelEvent::TextDelta { delta, .. })) if delta == "part1"
    ));

    cancel.cancel();
    let cancelled = tokio::time::timeout(Duration::from_secs(2), stream.next())
        .await
        .expect("stream must cancel promptly");
    assert!(matches!(cancelled, Some(Err(LlmError::Cancelled))));
}
