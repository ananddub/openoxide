use super::*;

#[test]
fn detects_provider_and_builds_versioned_url() {
    assert_eq!(
        AiProviderKind::detect("https://api.anthropic.com/v1"),
        AiProviderKind::Anthropic
    );
}

#[test]
fn strips_markdown_json_fence() {
    assert_eq!(strip_json_fence("```json\n{\"ok\":true}\n```"), "{\"ok\":true}");
}

#[test]
fn detects_completion_tokens_requirement() {
    let body = "Unsupported parameter: 'max_tokens' is not supported with \
                    this model. Use 'max_completion_tokens' instead.";
    assert!(wants_completion_tokens(body));
    assert!(wants_completion_tokens("please use max_completion_tokens"));
    assert!(!wants_completion_tokens("rate limit exceeded"));
    assert!(!wants_completion_tokens("invalid api key"));
}

#[test]
fn openai_base_url_per_provider() {
    // bare host → append /v1
    assert_eq!(openai_base_url("https://api.openai.com"), "https://api.openai.com/v1");
    assert_eq!(openai_base_url("https://api.openai.com/"), "https://api.openai.com/v1");
    // already /v1 → preserved
    assert_eq!(
        openai_base_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1"
    );
    assert_eq!(
        openai_base_url("https://openrouter.ai/api/v1"),
        "https://openrouter.ai/api/v1"
    );
    // vendor version paths → preserved verbatim (the old code broke these
    // by appending /v1 → /api/paas/v4/v1 and /v1/openai/v1).
    assert_eq!(
        openai_base_url("https://api.z.ai/api/paas/v4"),
        "https://api.z.ai/api/paas/v4"
    );
    assert_eq!(
        openai_base_url("https://api.z.ai/api/paas/v4/"),
        "https://api.z.ai/api/paas/v4"
    );
    assert_eq!(
        openai_base_url("https://api.deepinfra.com/v1/openai"),
        "https://api.deepinfra.com/v1/openai"
    );
    assert_eq!(
        openai_base_url("https://api.perplexity.ai/v1"),
        "https://api.perplexity.ai/v1"
    );
}

#[test]
fn detects_temperature_rejection() {
    let body = "Unsupported value: 'temperature' does not support 0.2 with \
                    this model. Only the default (1) value is supported.";
    assert!(rejects_temperature(body));
    assert!(rejects_temperature("temperature is unsupported with this model"));
    assert!(!rejects_temperature("rate limit exceeded"));
    assert!(!rejects_temperature("invalid api key"));
}

#[test]
fn gemini_base_url_strips_version_suffix() {
    let mk = |u: &str| AiProviderConfig {
        api_url: u.into(),
        api_key: "k".into(),
        model: "m".into(),
    };
    let origin = "https://generativelanguage.googleapis.com";
    assert_eq!(mk(&format!("{origin}/v1beta")).gemini_base_url(), origin);
    assert_eq!(mk(&format!("{origin}/v1beta/")).gemini_base_url(), origin);
    assert_eq!(mk(&format!("{origin}/v1")).gemini_base_url(), origin);
    assert_eq!(mk(origin).gemini_base_url(), origin);
}

/// Live Gemini smoke test. Ignored by default (hits the network); run with:
///   GEMINI_API_KEY=... cargo test -p openoxide --lib \
///     utils::ai::client::tests::gemini_live -- --ignored --nocapture
#[tokio::test]
#[ignore = "network: needs GEMINI_API_KEY"]
async fn gemini_live() {
    // Mirror main.rs: reqwest's rustls build needs a crypto provider
    // installed once before any TLS client is built.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let key = std::env::var("GEMINI_API_KEY").expect("set GEMINI_API_KEY to run this ignored test");
    let config = AiProviderConfig {
        api_url: "https://generativelanguage.googleapis.com/v1beta".into(),
        api_key: key,
        model: "gemini-flash-latest".into(),
    };
    assert_eq!(config.kind(), AiProviderKind::Gemini, "url must detect Gemini");

    let client = AiClient;

    // 1. discover_models must return a non-empty, de-prefixed list.
    let models = client
        .discover_models(&config)
        .await
        .expect("discover_models should succeed against live Gemini");
    println!(
        "discovered {} models, sample: {:?}",
        models.len(),
        &models[..models.len().min(5)]
    );
    assert!(!models.is_empty(), "Gemini returned no models");
    assert!(
        models.iter().all(|m| !m.starts_with("models/")),
        "model ids should be de-prefixed"
    );

    // 2. test_connection (a real completion) must succeed.
    client
        .test_connection(&config)
        .await
        .expect("test_connection should succeed against live Gemini");

    // 3. a plain completion returns non-empty text.
    let text = client
        .complete_text(&config, "Reply with exactly: ok")
        .await
        .expect("complete_text should succeed");
    println!("gemini reply: {text:?}");
    assert!(!text.trim().is_empty(), "empty completion text");
}

#[test]
fn token_budget_is_read_from_the_environment_value() {
    assert_eq!(token_budget(None), 32768);
    assert_eq!(token_budget(Some(" 8192 ")), 8192);
    for invalid in ["", "0", "-1", "lots"] {
        assert_eq!(token_budget(Some(invalid)), 32768, "{invalid:?}");
    }
}
