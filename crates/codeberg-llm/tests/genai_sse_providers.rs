mod common;

use codeberg_llm::{
    AdapterPreference, CacheControl, ContentBlock, FinishReason, GenaiProvider, LlmProvider,
    Message, ModelEvent, ModelRequest, ModelTarget, ReasoningEffort, SystemBlock, ToolDefinition,
};
use common::{spawn_mock_server, MockReply};
use futures::StreamExt;
use serde_json::json;
use tokio_util::sync::CancellationToken;

fn grep_tool(cache_control: Option<CacheControl>) -> ToolDefinition {
    ToolDefinition {
        name: "grep".to_owned(),
        description: Some("Search files".to_owned()),
        input_schema: json!({
            "type": "object",
            "properties": { "pattern": { "type": "string" } },
            "required": ["pattern"]
        }),
        cache_control,
        strict: None,
    }
}

#[tokio::test]
async fn openai_chat_sse_streams_text_tool_calls_and_usage() {
    let sse = vec![
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"think\"}}]}\n\n".to_owned(),
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hi \"}}]}\n\n".to_owned(),
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"grep\",\"arguments\":\"{\\\"pat\"}}]}}]}\n\n".to_owned(),
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"tern\\\":\\\"abc\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n".to_owned(),
        "data: {\"id\":\"1\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25,\"prompt_tokens_details\":{\"cached_tokens\":40}}}\n\n".to_owned(),
        "data: [DONE]\n\n".to_owned(),
    ];
    let (base, captured) = spawn_mock_server(vec![MockReply::sse(sse)]).await;

    let mut target = ModelTarget::new("openai", "gpt-4o");
    target.adapter = Some(AdapterPreference::OpenAi);
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-openai-key".to_owned());

    let req = ModelRequest {
        target,
        system: vec![SystemBlock::new("Be concise.")],
        messages: vec![Message::user_text("Find abc")],
        tools: vec![grep_tool(None)],
        reasoning_effort: None,
        max_tokens: Some(128),
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let provider = GenaiProvider::new();
    let mut stream = provider
        .stream(req, CancellationToken::new())
        .await
        .unwrap();
    let mut events = Vec::new();
    while let Some(item) = stream.next().await {
        events.push(item.unwrap());
    }

    let reqs = captured.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path_and_query, "/v1/chat/completions");
    assert_eq!(reqs[0].headers["authorization"], "Bearer test-openai-key");
    assert_eq!(reqs[0].body["stream_options"]["include_usage"], true);

    let tool_deltas: String = events
        .iter()
        .filter_map(|ev| match ev {
            ModelEvent::ToolCallDelta { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tool_deltas, r#"{"pattern":"abc"}"#);

    assert!(events.iter().any(|ev| matches!(
        ev,
        ModelEvent::ToolCallEnd { id, name, arguments, .. }
            if id == "call_1" && name == "grep" && arguments == &json!({ "pattern": "abc" })
    )));
    assert!(events.iter().any(|ev| matches!(
        ev,
        ModelEvent::Usage(u) if u.input_tokens == 100 && u.output_tokens == 25 && u.cache_read_tokens == 40
    )));
    assert!(events.iter().any(|ev| matches!(
        ev,
        ModelEvent::Finish {
            reason: FinishReason::ToolCalls
        }
    )));
}

#[tokio::test]
async fn anthropic_sse_preserves_cache_control_thinking_signature_and_tool_use() {
    let turn1_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":50,\"cache_creation_input_tokens\":20,\"cache_read_input_tokens\":30,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"sig-\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Step 1\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"abc\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"grep\",\"input\":{}}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"pattern\\\":\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"xyz\\\"}\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":42}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":80,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Done.\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("anthropic", "claude-sonnet-4-6");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-ant-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: vec![SystemBlock::new("Cached rules").with_cache_control(CacheControl::Ephemeral)],
        messages: vec![Message::user_text("Search xyz")],
        tools: vec![grep_tool(Some(CacheControl::Ephemeral))],
        reasoning_effort: Some(ReasoningEffort::High),
        max_tokens: Some(1024),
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

    assert_eq!(res1.finish_reason, FinishReason::ToolCalls);
    let usage1 = res1.usage.unwrap();
    assert_eq!(usage1.input_tokens, 100);
    assert_eq!(usage1.cache_write_tokens, 20);
    assert_eq!(usage1.cache_read_tokens, 30);
    assert_eq!(usage1.output_tokens, 42);
    assert!(res1.content.iter().any(|b| matches!(
        b,
        ContentBlock::Reasoning { text, signature }
            if text == "Step 1" && signature.as_deref() == Some("sig-abc")
    )));

    req.messages.push(Message::assistant(res1.content));
    req.messages.push(Message::tool_result(
        "toolu_1",
        Some("grep".to_owned()),
        json!({ "hits": 1 }),
        false,
    ));

    let res2 = provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(res2.finish_reason, FinishReason::Stop);

    let reqs = captured.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path_and_query, "/v1/messages");
    assert_eq!(reqs[0].headers["x-api-key"], "test-ant-key");
    assert_eq!(
        reqs[0].body["system"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(
        reqs[0].body["tools"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(
        reqs[1].body["messages"][1]["content"][0]["type"],
        "thinking"
    );
    assert_eq!(
        reqs[1].body["messages"][1]["content"][0]["signature"],
        "sig-abc"
    );
}

#[tokio::test]
async fn openai_responses_sse_sends_instructions_and_streams_events() {
    let sse = vec![
        "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n".to_owned(),
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello resp\"}\n\n".to_owned(),
        "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5-mini\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":12,\"output_tokens\":4,\"output_tokens_details\":{\"reasoning_tokens\":2},\"total_tokens\":16}}}\n\n".to_owned(),
    ];
    let (base, captured) = spawn_mock_server(vec![MockReply::sse(sse)]).await;

    let mut target = ModelTarget::new("openai", "gpt-5-mini");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-resp-key".to_owned());

    let req = ModelRequest {
        target,
        system: vec![SystemBlock::new("Use short sentences.")],
        messages: vec![Message::user_text("Hi")],
        tools: Vec::new(),
        reasoning_effort: Some(ReasoningEffort::XHigh),
        max_tokens: Some(64),
        temperature: None,
        response_format: None,
        cache_control: Some(CacheControl::Ephemeral24h),
        prompt_cache_key: Some("stable-cache-key".to_owned()),
    };

    let res = GenaiProvider::new()
        .generate(req, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(res.finish_reason, FinishReason::Stop);
    assert_eq!(res.usage.unwrap().reasoning_tokens, 2);
    assert!(matches!(&res.content[0], ContentBlock::Text { text } if text == "Hello resp"));
    let reqs = captured.lock().unwrap();
    assert_eq!(reqs[0].path_and_query, "/v1/responses");
    assert_eq!(reqs[0].body["instructions"], "Use short sentences.");
    assert_eq!(reqs[0].body["reasoning"]["effort"], "xhigh");
    assert_eq!(reqs[0].body["prompt_cache_key"], "stable-cache-key");
    assert_eq!(reqs[0].body["prompt_cache_retention"], "24h");
}

#[tokio::test]
async fn custom_auth_headers_avoid_duplicates_and_empty_adapter_defaults() {
    let openai_sse = vec![
        "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n".to_owned(),
        "data: [DONE]\n\n".to_owned(),
    ];
    let ant_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let gem_sse = vec![
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}],\"role\":\"model\"},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":5,\"candidatesTokenCount\":1}}\n\n".to_owned(),
    ];

    let (base, captured) = spawn_mock_server(vec![
        MockReply::sse(openai_sse.clone()),
        MockReply::sse(openai_sse),
        MockReply::sse(ant_sse),
        MockReply::sse(gem_sse.clone()),
        MockReply::sse(gem_sse),
    ])
    .await;

    let provider = GenaiProvider::new();

    let mut t1 = ModelTarget::new("gw", "m");
    t1.adapter = Some(AdapterPreference::OpenAiCompatible);
    t1.base_url = Some(format!("{base}/v1"));
    t1.headers
        .insert("authorization".to_owned(), "Bearer custom-tok".to_owned());

    let mut t2 = ModelTarget::new("gw", "m");
    t2.adapter = Some(AdapterPreference::OpenAiCompatible);
    t2.base_url = Some(format!("{base}/v1"));
    t2.headers
        .insert("x-api-key".to_owned(), "gw-key-only".to_owned());
    t2.headers.insert("X-Org".to_owned(), "acme".to_owned());

    let mut t3 = ModelTarget::new("anthropic", "claude-sonnet-4-6");
    t3.base_url = Some(format!("{base}/v1"));
    t3.headers
        .insert("authorization".to_owned(), "Bearer proxy-jwt".to_owned());

    let mut t4 = ModelTarget::new("google", "gemini-2.5-pro");
    t4.base_url = Some(format!("{base}/v1beta"));
    t4.headers
        .insert("X-Goog-Api-Key".to_owned(), "gem-custom-key".to_owned());

    let mut t5 = ModelTarget::new("google", "gemini-2.5-pro");
    t5.base_url = Some(format!("{base}/v1beta"));
    t5.headers
        .insert("Authorization".to_owned(), "Bearer oauth-token".to_owned());

    for target in [t1, t2, t3, t4, t5] {
        let req = ModelRequest {
            target,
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
        provider
            .generate(req, CancellationToken::new())
            .await
            .unwrap();
    }

    let reqs = captured.lock().unwrap();
    assert_eq!(reqs.len(), 5);

    let count_header = |req: &common::CapturedRequest, name: &str| {
        req.raw_headers.iter().filter(|(k, _)| k == name).count()
    };

    assert_eq!(count_header(&reqs[0], "authorization"), 1);
    assert_eq!(reqs[0].headers["authorization"], "Bearer custom-tok");

    assert_eq!(count_header(&reqs[1], "authorization"), 0);
    assert_eq!(count_header(&reqs[1], "x-api-key"), 1);
    assert_eq!(reqs[1].headers["x-api-key"], "gw-key-only");
    assert_eq!(reqs[1].headers["x-org"], "acme");

    assert_eq!(count_header(&reqs[2], "x-api-key"), 0);
    assert_eq!(count_header(&reqs[2], "authorization"), 1);
    assert_eq!(reqs[2].headers["authorization"], "Bearer proxy-jwt");
    assert_eq!(reqs[2].headers["anthropic-version"], "2023-06-01");

    assert_eq!(count_header(&reqs[3], "x-goog-api-key"), 1);
    assert_eq!(reqs[3].headers["x-goog-api-key"], "gem-custom-key");

    assert_eq!(count_header(&reqs[4], "x-goog-api-key"), 0);
    assert_eq!(count_header(&reqs[4], "authorization"), 1);
    assert_eq!(reqs[4].headers["authorization"], "Bearer oauth-token");
}

#[tokio::test]
async fn anthropic_replays_multi_block_thinking_and_redacted_thinking_verbatim() {
    let turn1_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Think A\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-1\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"enc-redacted-1\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Think B\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-2\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_2\",\"name\":\"grep\",\"input\":{}}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"pattern\\\":\\\"ok\\\"}\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":3}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":20}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":20,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"All set\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("anthropic", "claude-sonnet-4-6");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-ant-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("check")],
        tools: vec![grep_tool(None)],
        reasoning_effort: Some(ReasoningEffort::High),
        max_tokens: Some(1024),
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

    assert_eq!(res1.content.len(), 4);
    assert_eq!(
        res1.content[0],
        ContentBlock::Reasoning {
            text: "Think A".to_owned(),
            signature: Some("sig-1".to_owned()),
        }
    );
    assert_eq!(
        res1.content[1],
        ContentBlock::RedactedReasoning {
            data: "enc-redacted-1".to_owned(),
        }
    );
    assert_eq!(
        res1.content[2],
        ContentBlock::Reasoning {
            text: "Think B".to_owned(),
            signature: Some("sig-2".to_owned()),
        }
    );
    assert!(matches!(
        &res1.content[3],
        ContentBlock::ToolCall { id, name, .. } if id == "toolu_2" && name == "grep"
    ));

    req.messages.push(Message::assistant(res1.content));
    req.messages.push(Message::tool_result(
        "toolu_2",
        Some("grep".to_owned()),
        json!({ "hits": 1 }),
        false,
    ));

    provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();

    let reqs = captured.lock().unwrap();
    let assistant_content = reqs[1].body["messages"][1]["content"].as_array().unwrap();
    assert_eq!(assistant_content.len(), 4);
    assert_eq!(assistant_content[0]["type"], "thinking");
    assert_eq!(assistant_content[0]["thinking"], "Think A");
    assert_eq!(assistant_content[0]["signature"], "sig-1");
    assert_eq!(assistant_content[1]["type"], "redacted_thinking");
    assert_eq!(assistant_content[1]["data"], "enc-redacted-1");
    assert_eq!(assistant_content[2]["type"], "thinking");
    assert_eq!(assistant_content[2]["thinking"], "Think B");
    assert_eq!(assistant_content[2]["signature"], "sig-2");
    assert_eq!(assistant_content[3]["type"], "tool_use");
    assert_eq!(assistant_content[3]["id"], "toolu_2");
    assert_eq!(assistant_content[3]["name"], "grep");
}

#[tokio::test]
async fn anthropic_replays_empty_text_signed_thinking_with_tool_use() {
    let turn1_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-empty-1\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_empty\",\"name\":\"grep\",\"input\":{}}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"pattern\\\":\\\"foo\\\"}\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":10}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":20,\"output_tokens\":0}}}\n\n".to_owned(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_owned(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Done\"}}\n\n".to_owned(),
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_owned(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n".to_owned(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("anthropic", "claude-sonnet-4-6");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-ant-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("find foo")],
        tools: vec![grep_tool(None)],
        reasoning_effort: Some(ReasoningEffort::High),
        max_tokens: Some(1024),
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

    assert_eq!(res1.content.len(), 2);
    assert_eq!(
        res1.content[0],
        ContentBlock::Reasoning {
            text: String::new(),
            signature: Some("sig-empty-1".to_owned()),
        }
    );
    assert!(matches!(
        &res1.content[1],
        ContentBlock::ToolCall { id, name, .. } if id == "toolu_empty" && name == "grep"
    ));

    // Also mix in an unsigned reasoning block to verify Anthropic omits it without unpairing.
    let mut replay_blocks = res1.content;
    replay_blocks.insert(
        0,
        ContentBlock::Reasoning {
            text: "unsigned foreign reasoning".to_owned(),
            signature: None,
        },
    );

    req.messages.push(Message::assistant(replay_blocks));
    req.messages.push(Message::tool_result(
        "toolu_empty",
        Some("grep".to_owned()),
        json!({ "hits": 0 }),
        false,
    ));

    provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();

    let reqs = captured.lock().unwrap();
    let assistant_content = reqs[1].body["messages"][1]["content"].as_array().unwrap();
    assert_eq!(assistant_content.len(), 2);
    assert_eq!(assistant_content[0]["type"], "thinking");
    assert_eq!(assistant_content[0]["thinking"], "");
    assert_eq!(assistant_content[0]["signature"], "sig-empty-1");
    assert_eq!(assistant_content[1]["type"], "tool_use");
    assert_eq!(assistant_content[1]["id"], "toolu_empty");
}

#[tokio::test]
async fn openai_responses_preserves_text_only_encrypted_content_across_turns() {
    let turn1_sse = vec![
        "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n".to_owned(),
        "data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"summary\":[],\"encrypted_content\":\"enc-resp-text-only-1\"}}\n\n".to_owned(),
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Answer 1\"}\n\n".to_owned(),
        "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5-mini\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"total_tokens\":15}}}\n\n".to_owned(),
    ];
    let turn2_sse = vec![
        "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_2\"}}\n\n".to_owned(),
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Answer 2\"}\n\n".to_owned(),
        "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_2\",\"model\":\"gpt-5-mini\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":20,\"output_tokens\":5,\"total_tokens\":25}}}\n\n".to_owned(),
    ];
    let (base, captured) =
        spawn_mock_server(vec![MockReply::sse(turn1_sse), MockReply::sse(turn2_sse)]).await;

    let mut target = ModelTarget::new("openai", "gpt-5-mini");
    target.base_url = Some(format!("{base}/v1"));
    target.api_key = Some("test-resp-key".to_owned());

    let mut req = ModelRequest {
        target,
        system: Vec::new(),
        messages: vec![Message::user_text("First turn")],
        tools: Vec::new(),
        reasoning_effort: Some(ReasoningEffort::Medium),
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

    assert!(res1.content.iter().any(|b| matches!(
        b,
        ContentBlock::Reasoning { signature, .. } if signature.as_deref() == Some("enc-resp-text-only-1")
    )));

    req.messages.push(Message::assistant(res1.content));
    req.messages.push(Message::user_text("Follow up"));

    provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();

    let reqs = captured.lock().unwrap();
    let input_items = reqs[1].body["input"].as_array().unwrap();
    assert!(input_items.iter().any(|item| {
        item["type"] == "reasoning" && item["encrypted_content"] == "enc-resp-text-only-1"
    }));
}
