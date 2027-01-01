use std::path::Path;

use codeberg_llm::{
    estimate_cost_usd, estimate_optional_cost_usd, parse_pricing, resolve_target,
    sanitize_error_message, AdapterPreference, DecisionApi, LlmError, ModelInput, ModelRegistry,
    ModelTarget, ReasoningEffort, TokenUsage,
};
use serde_json::json;

#[test]
fn sanitize_redacts_common_credentials_and_bounds_length() {
    let raw = concat!(
        "auth failed\n",
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.def\n",
        "Basic dXNlcjpwYXNz\n",
        "key=sk-ant-api03-1234567890abcdef ",
        "sk-proj-1234567890abcdef ",
        "sk-1234567890abcdef1234 ",
        "AIzaSyD1234567890abcdefg ",
        "ghp_1234567890abcdef1234 ",
        "xoxb-1234567890-abcdef ",
        "api_key=my_secret_value ",
        "x-api-key: another_secret ",
        "x-goog-api-key: goog_secret",
    );

    let clean = sanitize_error_message(raw);

    assert!(!clean.contains('\n'));
    assert!(!clean.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(!clean.contains("dXNlcjpwYXNz"));
    assert!(!clean.contains("sk-ant-api03-1234567890abcdef"));
    assert!(!clean.contains("sk-proj-1234567890abcdef"));
    assert!(!clean.contains("sk-1234567890abcdef1234"));
    assert!(!clean.contains("AIzaSyD1234567890abcdefg"));
    assert!(!clean.contains("ghp_1234567890abcdef1234"));
    assert!(!clean.contains("xoxb-1234567890-abcdef"));
    assert!(!clean.contains("my_secret_value"));
    assert!(!clean.contains("another_secret"));
    assert!(!clean.contains("goog_secret"));
    assert!(clean.contains("[redacted]"));

    assert_eq!(sanitize_error_message("   \n  "), "provider_request_failed");

    let long = "x".repeat(700);
    let truncated = sanitize_error_message(&long);
    assert_eq!(truncated.chars().count(), 512);
    assert!(truncated.ends_with("..."));
}

#[test]
fn pricing_validates_rates_and_estimates_usd_cost() {
    assert_eq!(parse_pricing(None, "custom:m").unwrap(), None);

    let zero = parse_pricing(
        Some(&json!({ "input": 0, "output": 0, "cache_read": 0, "cache_write": 0 })),
        "custom:local",
    )
    .unwrap()
    .unwrap();
    assert_eq!(zero.cache_read, Some(0.0));
    assert_eq!(zero.cache_write, Some(0.0));

    for invalid in [
        json!(null),
        json!([]),
        json!({ "input": 1 }),
        json!({ "input": -1, "output": 2 }),
        json!({ "input": "1", "output": 2 }),
        json!({ "input": 1, "output": 2, "cache_read": -0.1 }),
    ] {
        let err = parse_pricing(Some(&invalid), "custom:m").unwrap_err();
        assert_eq!(err.code(), "configuration_error");
        assert!(err.to_string().contains("invalid pricing"));
    }

    let pricing = parse_pricing(
        Some(&json!({ "input": 3.0, "output": 15.0, "cache_read": 0.3, "cache_write": 3.75 })),
        "anthropic:sonnet",
    )
    .unwrap()
    .unwrap();

    let usage = TokenUsage {
        input_tokens: 1_000,
        output_tokens: 200,
        cache_read_tokens: 400,
        cache_write_tokens: 100,
    };
    let cost = estimate_cost_usd(&usage, &pricing).unwrap();
    let expected = (500.0 * 3.0 + 200.0 * 15.0 + 400.0 * 0.3 + 100.0 * 3.75) / 1_000_000.0;
    assert!((cost - expected).abs() < 1e-12);

    let no_cache_pricing = parse_pricing(Some(&json!({ "input": 2.0, "output": 8.0 })), "openai:m")
        .unwrap()
        .unwrap();
    assert_eq!(estimate_cost_usd(&usage, &no_cache_pricing), None);

    let overflowing = TokenUsage {
        input_tokens: 100,
        output_tokens: 10,
        cache_read_tokens: 200,
        cache_write_tokens: 0,
    };
    assert_eq!(estimate_cost_usd(&overflowing, &pricing), None);

    assert_eq!(
        estimate_optional_cost_usd(Some(1_000), Some(200), None, Some(0), Some(&pricing)),
        None
    );
    assert_eq!(
        estimate_optional_cost_usd(Some(1_000), Some(200), Some(400), Some(100), Some(&pricing)),
        Some(cost)
    );
}

#[test]
fn registry_parses_providers_models_decisions_and_resolves_targets() {
    let yaml = r#"
decisions: openrouter:fast-judge
providers:
  anthropic:
    apiKeyEnv: ANTHROPIC_API_KEY
    models:
      sonnet:
        model: claude-sonnet-4-6
        label: Claude Sonnet
        context_window: 200000
        efforts: [provider-default, low, high]
        inputs: [text, vision, pdf]
        pricing:
          input: 3.0
          output: 15.0
          cache_read: 0.3
          cache_write: 3.75
        instructions: prompts/sonnet.md
  custom-gw:
    adapter: openai_compatible
    baseURL: http://127.0.0.1:9000/compat/v1
    api_key_env: CUSTOM_GW_KEY
    headers:
      X-Org-Id: acme
    models:
      coder:
        model: local-coder-v1
        context_window: 32768
        efforts: [provider-default, medium]
  openrouter:
    decision_models:
      fast-judge:
        model: openai/gpt-5-nano
        label: Fast Judge
"#;

    let registry = ModelRegistry::from_yaml(yaml, Path::new("/cfg/codeberg")).unwrap();

    assert_eq!(registry.models().len(), 2);
    assert_eq!(registry.decision_models().len(), 1);
    assert_eq!(registry.default_decision(), Some("openrouter:fast-judge"));

    let sonnet = registry
        .models()
        .iter()
        .find(|m| m.key == "anthropic:sonnet")
        .unwrap();
    assert_eq!(
        sonnet.inputs,
        vec![ModelInput::Text, ModelInput::Vision, ModelInput::Pdf]
    );
    assert_eq!(
        sonnet.efforts,
        vec![
            ReasoningEffort::ProviderDefault,
            ReasoningEffort::Low,
            ReasoningEffort::High
        ]
    );
    assert_eq!(
        sonnet
            .overrides
            .as_ref()
            .and_then(|o| o.instructions_file.as_deref()),
        Some(Path::new("/cfg/codeberg/prompts/sonnet.md"))
    );

    let target = registry.resolve_target("custom-gw:coder").unwrap();
    assert_eq!(target.provider, "custom-gw");
    assert_eq!(target.model, "local-coder-v1");
    assert_eq!(target.adapter, Some(AdapterPreference::OpenAiCompatible));
    assert_eq!(
        target.base_url.as_deref(),
        Some("http://127.0.0.1:9000/compat/v1/")
    );
    assert_eq!(target.api_key_env.as_deref(), Some("CUSTOM_GW_KEY"));
    assert_eq!(
        target.headers.get("X-Org-Id").map(String::as_str),
        Some("acme")
    );

    let decision = &registry.decision_models()[0];
    assert_eq!(decision.api, DecisionApi::SystemOne);
    assert_eq!(
        decision.endpoint,
        "https://openrouter.ai/api/alpha/decisions"
    );
    assert_eq!(decision.api_key_env, "OPENROUTER_API_KEY");

    let available = registry.available_models(|name| name == "CUSTOM_GW_KEY");
    assert_eq!(available.len(), 1);
    assert_eq!(available[0].key, "custom-gw:coder");

    let decisions = registry.available_decision_models(|name| name == "OPENROUTER_API_KEY");
    assert_eq!(decisions.len(), 1);
}

#[test]
fn registry_rejects_invalid_max_effort_and_decision_endpoint() {
    let bad_max = r#"
providers:
  anthropic:
    models:
      sonnet:
        context_window: 200000
        efforts: [max]
"#;
    let err = ModelRegistry::from_yaml(bad_max, Path::new(".")).unwrap_err();
    assert!(matches!(err, LlmError::Configuration(_)));

    let bad_endpoint = r#"
providers:
  openai:
    models:
      gpt:
        context_window: 8192
        efforts: [low]
  cf:
    decision_api: cloudflare
    decision_endpoint: https://example.com/decide?token=leak
    decision_api_key_env: CF_KEY
    decision_models:
      m:
        model: m
"#;
    let err = ModelRegistry::from_yaml(bad_endpoint, Path::new(".")).unwrap_err();
    assert!(matches!(err, LlmError::Configuration(_)));
}

#[test]
fn target_debug_redacts_api_key_and_header_values() {
    let mut target = ModelTarget::new("custom", "model-x");
    target.base_url = Some("http://127.0.0.1:4000/v1".to_owned());
    target.api_key = Some("sk-super-secret-value".to_owned());
    target
        .headers
        .insert("Authorization".to_owned(), "Bearer top-secret".to_owned());

    let debug_text = format!("{target:?}");
    assert!(!debug_text.contains("sk-super-secret-value"));
    assert!(!debug_text.contains("top-secret"));
    assert!(debug_text.contains("[redacted]"));
    assert!(debug_text.contains("Authorization"));

    let resolved = resolve_target(&target).unwrap();
    assert_eq!(resolved.endpoint.base_url(), "http://127.0.0.1:4000/v1/");
    assert!(resolved.cache_key.is_none());
}
