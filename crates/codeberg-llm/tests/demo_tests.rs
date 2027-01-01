use std::time::Duration;

use codeberg_llm::demo_answer::demo_failure;
use codeberg_llm::demo_prompts::{CHAT_TITLE_SYSTEM, EXTRACTION_SYSTEM};
use codeberg_llm::{
    ContentBlock, DemoProvider, FinishReason, LlmError, LlmProvider, Message, ModelEvent,
    ModelRequest, ModelTarget, SystemBlock, ToolDefinition,
};
use futures::StreamExt;
use serde_json::json;
use tokio_util::sync::CancellationToken;

fn base_request(prompt: &str) -> ModelRequest {
    ModelRequest {
        target: ModelTarget::new("demo", "agent"),
        system: Vec::new(),
        messages: vec![Message::user_text(prompt)],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: None,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    }
}

fn grep_tool() -> ToolDefinition {
    ToolDefinition {
        name: "grep".to_owned(),
        description: Some("Search project files".to_owned()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string" }
            },
            "required": ["pattern"]
        }),
        cache_control: None,
        strict: None,
    }
}

#[tokio::test]
async fn demo_plain_and_long_skip_tools_and_stream_markdown() {
    let provider = DemoProvider::new(0);
    let mut req = base_request("give me a plain long answer");
    req.tools.push(grep_tool());

    let res = provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(res.finish_reason, FinishReason::Stop);

    let text = res
        .content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap();

    assert!(text.contains("> No tool was called for this reply."));
    assert!(text.contains("### Section 12"));
    assert!(res.usage.is_some());
}

#[tokio::test]
async fn demo_greps_longest_word_then_quotes_tool_result() {
    let provider = DemoProvider::new(0);
    let mut req = base_request("Where is chunking implemented?");
    req.tools.push(grep_tool());

    let first = provider
        .generate(req.clone(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(first.finish_reason, FinishReason::ToolCalls);

    let (call_id, name, args) = first
        .content
        .iter()
        .find_map(|block| match block {
            ContentBlock::ToolCall {
                id,
                name,
                arguments,
                ..
            } => Some((id.clone(), name.clone(), arguments.clone())),
            _ => None,
        })
        .unwrap();

    assert_eq!(name, "grep");
    assert_eq!(args["pattern"], "implemented");
    assert_eq!(args["literal"], true);
    assert_eq!(args["limit"], 5);

    req.messages.push(Message::assistant(first.content));
    req.messages.push(Message::tool_result(
        call_id,
        Some("grep".to_owned()),
        json!({ "matches": ["core/src/chunker.c:12"] }),
        false,
    ));

    let second = provider
        .generate(req, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(second.finish_reason, FinishReason::Stop);

    let text = second
        .content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap();

    assert!(text.contains("core/src/chunker.c:12"));
}

#[tokio::test]
async fn demo_titles_only_for_exact_title_system_prompt() {
    let provider = DemoProvider::new(0);

    let mut title_req = base_request("- Where is search\n- How does indexing work");
    title_req.system.push(SystemBlock::new(CHAT_TITLE_SYSTEM));
    let title_res = provider
        .generate(title_req, CancellationToken::new())
        .await
        .unwrap();
    let title_text = match &title_res.content[0] {
        ContentBlock::Text { text } => text.as_str(),
        other => panic!("expected text block, got {other:?}"),
    };
    assert_eq!(title_text, "<title>How does indexing work</title>");

    let mut other_req = base_request("How does indexing work");
    other_req
        .system
        .push(SystemBlock::new("Explain HTML tags such as <title>."));
    let other_res = provider
        .generate(other_req, CancellationToken::new())
        .await
        .unwrap();
    let other_text = other_res
        .content
        .iter()
        .find_map(|b| match b {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap();
    assert!(!other_text.starts_with("<title>"));
}

#[tokio::test]
async fn demo_fails_when_requested_in_stream_and_generate() {
    let provider = DemoProvider::new(0);

    let err = provider
        .generate(base_request("please fail now"), CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "provider_error");
    assert!(err.to_string().contains(demo_failure()));

    let mut stream = provider
        .stream(base_request("please fail now"), CancellationToken::new())
        .await
        .unwrap();
    let item = stream.next().await.unwrap().unwrap_err();
    assert!(item.to_string().contains(demo_failure()));
    assert!(stream.next().await.is_none());

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let cancel_err = provider
        .generate(base_request("hello"), cancelled)
        .await
        .unwrap_err();
    assert!(matches!(cancel_err, LlmError::Cancelled));
}

#[tokio::test(start_paused = true)]
async fn demo_think_pause_and_learning_delay_honor_cancellation() {
    let provider = DemoProvider::new(10);

    let usual = reasoning_wait_ms(&provider, "How does indexing work").await;
    let long = reasoning_wait_ms(&provider, "think about indexing").await;
    assert!(usual > 0);
    assert!(long > usual * 5);

    let mut learn_req = base_request(r#"{"question":"Where is chunking?"}"#);
    learn_req.system.push(SystemBlock::new(format!(
        "{EXTRACTION_SYSTEM}\nExtra context."
    )));

    let learn_provider = DemoProvider::new(20);
    let handle = tokio::spawn(async move {
        learn_provider
            .generate(learn_req, CancellationToken::new())
            .await
    });

    tokio::time::advance(Duration::from_millis(2_500)).await;
    assert!(!handle.is_finished());

    tokio::time::advance(Duration::from_millis(3_000)).await;
    let res = handle.await.unwrap().unwrap();
    let raw = match &res.content[0] {
        ContentBlock::Text { text } => text,
        other => panic!("expected json text, got {other:?}"),
    };
    let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
    assert_eq!(parsed["action"], "none");

    let cancel = CancellationToken::new();
    let mut slow_stream = provider
        .stream(base_request("think slowly"), cancel.clone())
        .await
        .unwrap();
    assert!(matches!(
        slow_stream.next().await,
        Some(Ok(ModelEvent::ReasoningStart { .. }))
    ));
    cancel.cancel();
    assert!(matches!(
        slow_stream.next().await,
        Some(Err(LlmError::Cancelled))
    ));
}

async fn reasoning_wait_ms(provider: &DemoProvider, prompt: &str) -> u64 {
    let mut stream = provider
        .stream(base_request(prompt), CancellationToken::new())
        .await
        .unwrap();

    while let Some(Ok(event)) = stream.next().await {
        if matches!(event, ModelEvent::ReasoningStart { .. }) {
            break;
        }
    }

    let start = tokio::time::Instant::now();
    let next_fut = stream.next();
    tokio::pin!(next_fut);

    let mut waited = 0u64;
    loop {
        tokio::select! {
            biased;
            res = &mut next_fut => {
                assert!(matches!(res, Some(Ok(ModelEvent::ReasoningDelta { .. }))));
                return start.elapsed().as_millis() as u64;
            }
            () = tokio::time::sleep(Duration::from_millis(50)) => {
                waited += 50;
                assert!(waited < 20_000, "timed out waiting for reasoning delta");
            }
        }
    }
}
