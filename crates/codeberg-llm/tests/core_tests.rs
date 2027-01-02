use std::path::Path;

use codeberg_llm::{
    estimate_cost_usd, estimate_optional_cost_usd, parse_pricing, resolve_target,
    sanitize_error_message, AdapterPreference, DecisionApi, LlmError, ModelInput, ModelRegistry,
    ModelTarget, ReasoningEffort, TokenUsage,
};
use serde_json::json;

#[test]
fn sanitize_redacts_common_credentials_and_bounds_length() {
    let fake_jwt = ["eyJhbGciOiJIUzI1NiJ9", "abc", "def"].join(".");
    let raw = format!(
        concat!(
            "auth failed\n",
            "Authorization: {scheme} {jwt}\n",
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
        ),
        scheme = "Bearer",
        jwt = fake_jwt,
    );

    let clean = sanitize_error_message(&raw);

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
        reasoning_tokens: 0,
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
        reasoning_tokens: 0,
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

#[test]
fn tier_parsing_and_xhigh_effort_serde_match_contract() {
    let yaml = r#"
providers:
  openai:
    models:
      fast-one:
        context_window: 128000
        efforts: [low, xhigh, max]
        tier: "  Light  "
      std-one:
        context_window: 128000
        efforts: [medium]
        tier: STANDARD
"#;

    let registry = ModelRegistry::from_yaml(yaml, Path::new(".")).unwrap();
    assert_eq!(
        registry.models()[0].overrides.as_ref().and_then(|o| o.tier),
        Some(codeberg_llm::ModelTier::Light)
    );
    assert_eq!(
        registry.models()[1].overrides.as_ref().and_then(|o| o.tier),
        Some(codeberg_llm::ModelTier::Standard)
    );
    assert!(registry.models()[0]
        .efforts
        .contains(&ReasoningEffort::XHigh));
    assert_eq!(
        serde_json::to_value(ReasoningEffort::XHigh).unwrap(),
        json!("xhigh")
    );
    assert_eq!(
        serde_json::from_value::<ReasoningEffort>(json!("xhigh")).unwrap(),
        ReasoningEffort::XHigh
    );

    for invalid_tier in ["fast", "capable", "turbo"] {
        let bad_yaml = format!(
            "providers:\n  openai:\n    models:\n      m:\n        context_window: 8192\n        efforts: [low]\n        tier: {invalid_tier}\n"
        );
        let err = ModelRegistry::from_yaml(&bad_yaml, Path::new(".")).unwrap_err();
        assert!(matches!(err, LlmError::Configuration(_)));
    }
}

#[test]
fn registry_preserves_yaml_order_trims_specs_and_validates_decision_types() {
    let yaml = r#"
providers:
  zeta:
    base_url: http://127.0.0.1:8001/v1
    headers:
      x-api-key: gw-secret
    models:
      z-model:
        context_window: 16384
        efforts: [low]
      a-model:
        context_window: 16384
        efforts: [low]
  alpha:
    base_url: http://127.0.0.1:8002/v1
    headers:
      x-goog-api-key: goog-secret
    models:
      b-model:
        context_window: 16384
        efforts: [low]
"#;

    let registry = ModelRegistry::from_yaml(yaml, Path::new(".")).unwrap();
    let provider_names: Vec<&str> = registry.providers().map(|p| p.name.as_str()).collect();
    assert_eq!(provider_names, vec!["zeta", "alpha"]);

    let model_keys: Vec<&str> = registry.models().iter().map(|m| m.key.as_str()).collect();
    assert_eq!(
        model_keys,
        vec!["zeta:z-model", "zeta:a-model", "alpha:b-model"]
    );

    let available = registry.available_models(|_| false);
    assert_eq!(available.len(), 3);

    let trimmed = registry.resolve_target(" zeta : custom-wire ").unwrap();
    assert_eq!(trimmed.provider, "zeta");
    assert_eq!(trimmed.model, "custom-wire");
    assert_eq!(
        trimmed.base_url.as_deref(),
        Some("http://127.0.0.1:8001/v1/")
    );

    for bad_decision_yaml in [
        "providers:\n  openai:\n    models:\n      m: { context_window: 8192, efforts: [low] }\n    decision_endpoint: 123\n    decision_models:\n      d: { model: d }\n",
        "providers:\n  openai:\n    models:\n      m: { context_window: 8192, efforts: [low] }\n    decision_api_key_env: true\n    decision_models:\n      d: { model: d }\n",
        "providers:\n  openai:\n    models:\n      m: { context_window: 8192, efforts: [low] }\n    decision_models:\n      d: { model: 42 }\n",
        "providers:\n  openai:\n    models:\n      m: { context_window: 8192, efforts: [low] }\n    decision_models:\n      d: { label: [bad] }\n",
    ] {
        let err = ModelRegistry::from_yaml(bad_decision_yaml, Path::new(".")).unwrap_err();
        assert!(matches!(err, LlmError::Configuration(_)));
    }
}

#[test]
fn target_resolver_defaults_openai_to_responses_and_rejects_bad_urls() {
    let mut openai = ModelTarget::new("openai", "gpt-5-mini");
    openai.api_key = Some("k".to_owned());
    assert_eq!(
        resolve_target(&openai).unwrap().adapter_kind,
        genai::adapter::AdapterKind::OpenAIResp
    );

    let mut thinktank = ModelTarget::new("thinktank", "o3");
    thinktank.api_key = Some("k".to_owned());
    assert_eq!(
        resolve_target(&thinktank).unwrap().adapter_kind,
        genai::adapter::AdapterKind::OpenAIResp
    );

    let mut openai_query = openai.clone();
    openai_query.base_url = Some("https://example.test/openai/v1?api-version=2025-01".to_owned());
    assert!(resolve_target(&openai_query).is_ok());

    let mut openai_frag = openai;
    openai_frag.base_url = Some("https://example.test/v1#frag".to_owned());
    assert!(matches!(
        resolve_target(&openai_frag).unwrap_err(),
        LlmError::Configuration(_)
    ));

    for (provider, url) in [
        ("anthropic", "https://proxy.test/v1?foo=bar"),
        ("google", "https://proxy.test/v1beta?key=leak"),
    ] {
        let mut target = ModelTarget::new(provider, "m");
        target.api_key = Some("k".to_owned());
        target.base_url = Some(url.to_owned());
        assert!(matches!(
            resolve_target(&target).unwrap_err(),
            LlmError::Configuration(_)
        ));
    }
}

#[test]
fn sanitize_redacts_json_quoted_secrets_and_classifies_wrapped_stream_errors() {
    let json_err =
        r#"{"api_key": "json_secret_abc", "token": "tok_xyz_999", "x-api-key": "ant_val"}"#;
    let clean = sanitize_error_message(json_err);
    assert!(!clean.contains("json_secret_abc"));
    assert!(!clean.contains("tok_xyz_999"));
    assert!(!clean.contains("ant_val"));
    assert!(clean.contains("[redacted]"));

    let model_iden = genai::ModelIden::new(genai::adapter::AdapterKind::OpenAI, "gpt-5");
    let wrapped_401 = genai::Error::WebStream {
        model_iden: model_iden.clone(),
        cause: "not sse".to_owned(),
        error: Box::new(genai::Error::StreamResponseNotSse {
            status: axum::http::StatusCode::UNAUTHORIZED,
            content_type: "application/json".to_owned(),
            body: r#"{"api_key": "leaked_401"}"#.to_owned(),
        }),
    };
    let err_401 = codeberg_llm::classify_genai_error(wrapped_401);
    assert!(matches!(err_401, LlmError::Auth(ref msg) if !msg.contains("leaked_401")));

    let wrapped_502 = genai::Error::WebStream {
        model_iden: model_iden.clone(),
        cause: "not sse".to_owned(),
        error: Box::new(genai::Error::StreamResponseNotSse {
            status: axum::http::StatusCode::BAD_GATEWAY,
            content_type: "text/html".to_owned(),
            body: "bad gateway".to_owned(),
        }),
    };
    assert!(matches!(
        codeberg_llm::classify_genai_error(wrapped_502),
        LlmError::Provider {
            code: Some(502),
            ..
        }
    ));

    let bad_json = serde_json::from_str::<serde_json::Value>("{bad").unwrap_err();
    let wrapped_parse = genai::Error::WebStream {
        model_iden,
        cause: "parse".to_owned(),
        error: Box::new(genai::Error::StreamParse {
            model_iden: genai::ModelIden::new(genai::adapter::AdapterKind::OpenAI, "gpt-5"),
            serde_error: bad_json,
        }),
    };
    assert!(matches!(
        codeberg_llm::classify_genai_error(wrapped_parse),
        LlmError::InvalidResponse(_)
    ));
}
