use crate::*;

#[test]
fn serializes_provider_and_model_without_dropping_provider_blocks() {
    let mut config = Config {
        backend: Some("roder".to_string()),
        provider: Some("codex".to_string()),
        model: Some("roder/codex/gpt-5.5".to_string()),
        reasoning: Some("medium".to_string()),
        ..Config::default()
    };
    config.providers.insert(
        "openai".to_string(),
        ProviderConfig {
            api_key: Some("key".to_string()),
            ..ProviderConfig::default()
        },
    );

    let encoded = toml::to_string_pretty(&config).unwrap();
    assert!(encoded.contains("backend = \"roder\""));
    assert!(encoded.contains("provider = \"codex\""));
    assert!(encoded.contains("model = \"roder/codex/gpt-5.5\""));
    assert!(encoded.contains("[providers.openai]"));
    assert!(encoded.contains("api_key = \"key\""));
}

#[test]
fn deserializes_process_extensions_entries() {
    let config: Config = toml::from_str(
        r#"
        [[process_extensions]]
        id = "python-chat-completions"
        enabled = true
        manifest = "examples/non-rust-extensions/python-chat-completions/roder-extension.toml"
        command = "python3"
        args = ["-m", "roder_python_chat_provider"]
        cwd = "examples/non-rust-extensions/python-chat-completions"
        env = { PYTHONUNBUFFERED = "1" }
        event_filter = { kinds = ["turn.", "inference."] }

        [[process_extensions]]
        id = "disabled-extension"
        enabled = false
        manifest = "missing.toml"
        command = "false"
        "#,
    )
    .unwrap();

    assert_eq!(config.process_extensions.len(), 2);
    let python = &config.process_extensions[0];
    assert_eq!(python.id, "python-chat-completions");
    assert!(python.enabled);
    assert_eq!(python.command, "python3");
    assert_eq!(
        python.env.get("PYTHONUNBUFFERED").map(String::as_str),
        Some("1")
    );
    assert!(python.event_filter.matches("turn.started"));
    assert!(!config.process_extensions[1].enabled);

    let empty: Config = toml::from_str("provider = \"mock\"").unwrap();
    assert!(empty.process_extensions.is_empty());
}

#[test]
fn deserializes_openrouter_provider_attribution_config() {
    let config: Config = toml::from_str(
        r#"
        provider = "openrouter"
        model = "x-ai/grok-4.6"

        [providers.openrouter]
        api_key_env = "OPENROUTER_API_KEY"
        base_url = "https://openrouter.ai/api/v1"
        http_referer = "https://example.com"
        app_title = "Roder"
        "#,
    )
    .unwrap();

    let provider = config.providers.get("openrouter").unwrap();
    assert_eq!(config.provider.as_deref(), Some("openrouter"));
    assert_eq!(config.model.as_deref(), Some("x-ai/grok-4.6"));
    assert_eq!(provider.api_key_env.as_deref(), Some("OPENROUTER_API_KEY"));
    assert_eq!(
        provider.base_url.as_deref(),
        Some("https://openrouter.ai/api/v1")
    );
    assert_eq!(
        provider.http_referer.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(provider.app_title.as_deref(), Some("Roder"));
}

#[test]
fn deserializes_openrouter_provider_routing_config() {
    let config: Config = toml::from_str(
        r#"
        [providers.openrouter]
        service_tier = "flex"

        [providers.openrouter.routing]
        sort = "throughput"

        [providers.openrouter.model_routing."deepseek/deepseek-v4.1-flash"]
        only = ["deepinfra/fp8"]
        allow_fallbacks = false
        "#,
    )
    .unwrap();

    let provider = config.providers.get("openrouter").unwrap();
    assert_eq!(
        serde_json::Value::Object(provider.routing.clone().unwrap()),
        serde_json::json!({ "sort": "throughput" })
    );
    assert_eq!(
        serde_json::Value::Object(provider.model_routing["deepseek/deepseek-v4.1-flash"].clone()),
        serde_json::json!({ "only": ["deepinfra/fp8"], "allow_fallbacks": false })
    );
    assert_eq!(provider.service_tier.as_deref(), Some("flex"));
}

#[test]
fn deserializes_claude_code_provider_cli_config() {
    let config: Config = toml::from_str(
        r#"
        provider = "claude-code"
        model = "sonnet"

        [providers.claude-code]
        cli_path = "/usr/local/bin/claude"
        permission_mode = "default"
        setting_sources = ["user", "project"]
        "#,
    )
    .unwrap();

    let provider = config.providers.get("claude-code").unwrap();
    assert_eq!(config.provider.as_deref(), Some("claude-code"));
    assert_eq!(config.model.as_deref(), Some("sonnet"));
    assert_eq!(provider.cli_path.as_deref(), Some("/usr/local/bin/claude"));
    assert_eq!(provider.permission_mode.as_deref(), Some("default"));
    assert_eq!(
        provider.setting_sources.as_deref(),
        Some(&["user".to_string(), "project".to_string()][..])
    );
}

#[test]
fn deserializes_model_profile_and_model_overrides_by_model_ref() {
    let config: Config = toml::from_str(
        r#"
        [models."roder/openai/gpt-6.1-sol"]
        edit_tool = "patch"
        parallel_tool_calls = true

        [model_profiles."roder/openai/gpt-5.5"]
        edit_tool = "patch"
        schema_policy = "required_first_flat"
        instruction_overlay = "literal_tool_outputs"
        parallel_tool_calls = true
        auto_compact_token_limit = 180000

        [model_profiles."roder/openai/gpt-5.5".reasoning]
        orientation = "high"
        execution = "low"
        verification = "high"
        recovery = "medium"
        "#,
    )
    .unwrap();

    let model_key = roder_api::ModelRef::roder("openai", "gpt-6.1-sol");
    let model_cfg = config.models.get(&model_key).unwrap();
    assert_eq!(model_cfg.edit_tool.as_deref(), Some("patch"));
    assert_eq!(model_cfg.parallel_tool_calls, Some(true));

    let profile_key = roder_api::ModelRef::roder("openai", "gpt-5.5");
    let profile = config.model_profiles.get(&profile_key).unwrap();
    assert_eq!(profile.edit_tool.as_deref(), Some("patch"));
    assert_eq!(
        profile.schema_policy.as_deref(),
        Some("required_first_flat")
    );
    assert_eq!(
        profile.instruction_overlay.as_deref(),
        Some("literal_tool_outputs")
    );
    assert_eq!(profile.parallel_tool_calls, Some(true));
    assert_eq!(profile.auto_compact_token_limit, Some(180000));
    assert_eq!(
        profile
            .reasoning
            .as_ref()
            .and_then(|reasoning| reasoning.execution.as_deref()),
        Some("low")
    );

    // Non-canonical bare model keys are rejected.
    let err = toml::from_str::<Config>(
        r#"
        [model_profiles."gpt-5.5"]
        edit_tool = "patch"
        "#,
    )
    .unwrap_err();
    assert!(err.to_string().contains("<backend>/<provider>/<model_id>"));
}

#[test]
fn default_model_ref_resolves_canonical_and_split_forms() {
    let canonical: Config =
        toml::from_str(r#"model = "roder/fireworks/accounts/fireworks/models/qwen3-235b-a22b""#)
            .unwrap();
    assert_eq!(
        canonical.default_model_ref().unwrap(),
        Some(roder_api::ModelRef::roder(
            "fireworks",
            "accounts/fireworks/models/qwen3-235b-a22b"
        ))
    );

    let split_multi_slash: Config = toml::from_str(
        r#"
        provider = "fireworks"
        model = "accounts/fireworks/models/qwen3-235b-a22b"
        "#,
    )
    .unwrap();
    assert_eq!(
        split_multi_slash.default_model_ref().unwrap(),
        Some(roder_api::ModelRef::roder(
            "fireworks",
            "accounts/fireworks/models/qwen3-235b-a22b"
        ))
    );

    let external_split: Config = toml::from_str(
        r#"
        backend = "codex"
        provider = "openai"
        model = "gpt-6.2-astra"
        "#,
    )
    .unwrap();
    assert_eq!(
        external_split.default_model_ref().unwrap(),
        Some(roder_api::ModelRef::new("codex", "openai", "gpt-6.2-astra").unwrap())
    );

    let conflict: Config = toml::from_str(
        r#"
        backend = "codex"
        model = "roder/anthropic/claude-sonnet-5"
        "#,
    )
    .unwrap();
    assert!(conflict.default_model_ref().is_err());

    let provider_conflict: Config = toml::from_str(
        r#"
        provider = "openai"
        model = "roder/anthropic/claude-sonnet-5"
        "#,
    )
    .unwrap();
    assert!(provider_conflict.default_model_ref().is_err());
}

#[test]
fn deserializes_inference_router_config() {
    let config: Config = toml::from_str(
        r#"
        [inference_router]
        enabled = true
        router = "local-adaptive"
        profile = "coding"
        baseline_provider = "codex"
        baseline_model = "gpt-5.5"

        [inference_router.extension]
        objective = "balanced"

        [inference_router.extension.tiers.simple]
        provider = "codex"
        model = "gpt-5.4-mini"
        reasoning = "low"

        [inference_router.extension.tiers.strong]
        provider = "codex"
        model = "gpt-5.5"
        reasoning = "high"

        [inference_router.extension.profiles.coding]
        objective = "cost"
        default_tier = "simple"
        risk_floor_tier = "strong"
        classifier_prompt = "Classify this coding-agent turn."

        [inference_router.extension.profiles.coding.risk_floors]
        security = "strong"
        sandbox = "strong"

        [inference_router.extension.prices."codex/gpt-5.4-mini"]
        input_per_million = 0.25
        output_per_million = 2.0
        cached_input_per_million = 0.025

        [inference_router.extension.classifier_comparison]
        enabled = true
        prompt = "Future classifier comparison prompt"
        label = "classifier-v2"
        "#,
    )
    .unwrap();

    let router = config.inference_router.as_ref().unwrap();
    assert!(router.enabled);
    assert_eq!(router.router.as_deref(), Some("local-adaptive"));
    assert_eq!(router.profile.as_deref(), Some("coding"));
    assert_eq!(router.baseline_provider.as_deref(), Some("codex"));
    assert_eq!(router.baseline_model.as_deref(), Some("gpt-5.5"));
    assert_eq!(
        router
            .extension
            .get("tiers")
            .and_then(|tiers| tiers.get("simple"))
            .and_then(|tier| tier.get("reasoning"))
            .and_then(serde_json::Value::as_str),
        Some("low")
    );
    assert_eq!(
        router
            .extension
            .get("profiles")
            .and_then(|profiles| profiles.get("coding"))
            .and_then(|profile| profile.get("risk_floors"))
            .and_then(|floors| floors.get("security"))
            .and_then(serde_json::Value::as_str),
        Some("strong")
    );
    assert_eq!(
        router
            .extension
            .get("prices")
            .and_then(|prices| prices.get("codex/gpt-5.4-mini"))
            .and_then(|price| price.get("cached_input_per_million"))
            .and_then(serde_json::Value::as_f64),
        Some(0.025)
    );
    assert_eq!(
        router
            .extension
            .get("classifier_comparison")
            .and_then(|comparison| comparison.get("label"))
            .and_then(serde_json::Value::as_str),
        Some("classifier-v2")
    );
}

#[test]
fn inference_router_config_round_trips_defined_comparison_fields() {
    let config = Config {
        inference_router: Some(InferenceRouterConfig {
            enabled: true,
            router: Some("local-adaptive".to_string()),
            profile: Some("coding".to_string()),
            baseline_provider: Some("codex".to_string()),
            baseline_model: Some("gpt-5.5".to_string()),
            extension: serde_json::json!({
                "objective": "balanced",
                "tiers": {
                    "simple": {
                        "provider": "codex",
                        "model": "gpt-5.4-mini",
                        "reasoning": "low"
                    }
                },
                "classifier_comparison": {
                    "enabled": true,
                    "prompt": "compare later",
                    "label": "future-classifier"
                }
            }),
        }),
        ..Config::default()
    };

    let encoded = toml::to_string_pretty(&config).unwrap();
    let decoded: Config = toml::from_str(&encoded).unwrap();
    let router = decoded.inference_router.unwrap();

    assert!(router.enabled);
    assert_eq!(router.router.as_deref(), Some("local-adaptive"));
    assert_eq!(
        router
            .extension
            .get("tiers")
            .and_then(|tiers| tiers.get("simple"))
            .and_then(|tier| tier.get("model"))
            .and_then(serde_json::Value::as_str),
        Some("gpt-5.4-mini")
    );
    assert_eq!(
        router
            .extension
            .get("classifier_comparison")
            .and_then(|comparison| comparison.get("prompt"))
            .and_then(serde_json::Value::as_str),
        Some("compare later")
    );
}
