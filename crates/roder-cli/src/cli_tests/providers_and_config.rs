use roder_api::catalog::{
    DEFAULT_MODEL_ID, PROVIDER_CLAUDE_CODE, PROVIDER_CODEX, PROVIDER_FIREWORKS, PROVIDER_OPENAI,
    PROVIDER_OPENROUTER, PROVIDER_XIAOMI_MIMO, PROVIDER_XIAOMI_MIMO_TOKEN_PLAN,
};
use roder_extension_host::CustomInferenceProviderConfig;

use crate::bootstrap::provider_keys::{ProviderKeys, provider_keys, resolve_hopper_base_url};
use crate::bootstrap::providers::{
    custom_inference_providers, repair_unregistered_default_provider, resolve_provider_model,
};
use crate::bootstrap::runtime_config::resolve_model_parallel_tool_calls;
use crate::bootstrap::tools_and_runners::{
    resolve_model_tool_search_configs, resolve_provider_tool_search_configs,
    resolve_tool_search_config,
};
use crate::inference_provider_selection;

#[test]
fn hopper_base_url_prefers_config_then_primary_environment_variable() {
    let env = |key: &str| match key {
        "HOPPER_BASE_URL" => Some("https://primary.example/v1".to_string()),
        "RODER_HOPPER_BASE_URL" => Some("https://alias.example/v1".to_string()),
        _ => None,
    };
    assert_eq!(
        resolve_hopper_base_url(None, env).as_deref(),
        Some("https://primary.example/v1")
    );
    assert_eq!(
        resolve_hopper_base_url(Some("https://config.example/v1".into()), env).as_deref(),
        Some("https://config.example/v1")
    );
    assert_eq!(
        resolve_hopper_base_url(None, |key| {
            (key == "RODER_HOPPER_BASE_URL").then(|| "https://alias.example/v1".into())
        })
        .as_deref(),
        Some("https://alias.example/v1")
    );
}

#[test]
fn openai_ultrafast_config_reaches_resolved_provider_settings() {
    let config: roder_config::Config = serde_json::from_value(serde_json::json!({
        "providers": {
            "openai": { "service_tier": "ultrafast" },
            "openrouter": { "service_tier": "flex" }
        }
    }))
    .unwrap();
    let keys = provider_keys(&config);
    assert_eq!(keys.openai_service_tier.as_deref(), Some("ultrafast"));
    assert_eq!(
        keys.openrouter_routing.service_tier.as_deref(),
        Some("flex")
    );
    assert_eq!(
        provider_keys(&roder_config::Config::default()).openai_service_tier,
        None
    );
}

fn provider_keys_for_test() -> ProviderKeys {
    ProviderKeys {
        openai: None,
        openai_speech: None,
        google_speech_access_token: None,
        google_speech_api_key: None,
        google_speech_project_id: None,
        google_speech_location: None,
        anthropic: None,
        claude_code_cli_path: None,
        claude_code_permission_mode: None,
        claude_code_setting_sources: None,
        gemini: None,
        vertex_credentials_path: None,
        vertex_credentials_json: None,
        vertex_project: None,
        vertex_location: None,
        bedrock_bearer_token: None,
        bedrock_access_key_id: None,
        bedrock_secret_access_key: None,
        bedrock_session_token: None,
        bedrock_profile: None,
        bedrock_region: None,
        bedrock_base_url: None,
        bedrock_force_http1: false,
        xai: None,
        xai_base_url: None,
        opencode: None,
        opencode_base_url: None,
        opencode_project_id: None,
        opencode_go: None,
        opencode_go_base_url: None,
        opencode_go_project_id: None,
        openrouter: None,
        openrouter_base_url: None,
        openrouter_http_referer: None,
        openrouter_app_title: None,
        openrouter_routing: Default::default(),
        openai_service_tier: None,
        fireworks: None,
        fireworks_base_url: None,
        roder_cloud: None,
        roder_cloud_base_url: None,
        roder_cloud_web_url: None,
        cursor: None,
        cursor_access_token: None,
        cursor_agent_service_url: None,
        cursor_backend_base_url: None,
        xiaomi_mimo: None,
        xiaomi_mimo_base_url: None,
        xiaomi_mimo_token_plan: None,
        xiaomi_mimo_token_plan_base_url: None,
        kimi_code: None,
        kimi_code_base_url: None,
        synthetic: None,
        synthetic_base_url: None,
        deepseek: None,
        deepseek_base_url: None,
        hopper: None,
        hopper_base_url: None,
    }
}

#[test]
fn stock_inference_providers_derive_from_resolved_keys() {
    use roder_extension_host::InferenceProviderSelection;

    assert!(
        inference_provider_selection::providers_from_keys(&provider_keys_for_test(), false)
            .is_empty()
    );
    assert_eq!(
        inference_provider_selection::providers_from_keys(&provider_keys_for_test(), true),
        vec![InferenceProviderSelection::KimiCode]
    );

    let declared = inference_provider_selection::providers_from_keys(
        &ProviderKeys {
            anthropic: Some("anthropic-key".to_string()),
            openai: Some("openai-key".to_string()),
            vertex_credentials_json: Some("{}".to_string()),
            bedrock_profile: Some("vex-dev".to_string()),
            xai: Some("xai-key".to_string()),
            kimi_code: Some("kimi-key".to_string()),
            ..provider_keys_for_test()
        },
        false,
    );
    assert_eq!(
        declared,
        vec![
            InferenceProviderSelection::Anthropic,
            InferenceProviderSelection::OpenAi,
            InferenceProviderSelection::Vertex,
            InferenceProviderSelection::Bedrock,
            InferenceProviderSelection::Xai,
            InferenceProviderSelection::KimiCode,
        ]
    );
}

#[test]
fn provider_slash_model_sets_default_model() {
    let (provider, model) = resolve_provider_model(Some("codex/gpt-5.5".to_string()), None);
    assert_eq!(provider, "codex");
    assert_eq!(model.as_deref(), Some("gpt-5.5"));
}

#[test]
fn fireworks_provider_slash_model_preserves_account_scoped_model_id() {
    let (provider, model) = resolve_provider_model(
        Some("fireworks/accounts/fireworks/models/qwen3-235b-a22b".to_string()),
        None,
    );

    assert_eq!(provider, PROVIDER_FIREWORKS);
    assert_eq!(
        model.as_deref(),
        Some("accounts/fireworks/models/qwen3-235b-a22b")
    );
}

#[test]
fn xai_provider_aliases_normalize_with_provider_slash_model() {
    let (provider, model) = resolve_provider_model(Some("x.ai/grok-4.3".to_string()), None);
    assert_eq!(provider, "xai");
    assert_eq!(model.as_deref(), Some("grok-4.3"));

    let (provider, model) =
        resolve_provider_model(Some("xai-oauth/grok-4.20-0309-reasoning".to_string()), None);
    assert_eq!(provider, "supergrok");
    assert_eq!(model.as_deref(), Some("grok-4.20-0309-reasoning"));
}

#[test]
fn explicit_model_wins_over_provider_slash_model() {
    let (provider, model) = resolve_provider_model(
        Some("codex/gpt-5.4-mini".to_string()),
        Some("gpt-5.5".to_string()),
    );
    assert_eq!(provider, "codex");
    assert_eq!(model.as_deref(), Some("gpt-5.5"));
}

#[test]
fn tool_search_config_resolves_global_provider_and_model_overrides() {
    let global = roder_config::ToolSearchConfig {
        mode: Some("auto".to_string()),
        max_catalog_items: Some(100),
        include_mcp: Some(true),
        include_skills: Some(true),
        fallback_to_explicit_tools: Some(true),
        provider_variant: Some("regex".to_string()),
    };
    let provider = roder_config::ToolSearchConfig {
        include_skills: Some(false),
        provider_variant: Some("bm25".to_string()),
        ..Default::default()
    };
    let model = roder_config::ToolSearchConfig {
        mode: Some("provider_native".to_string()),
        max_catalog_items: Some(25),
        ..Default::default()
    };

    let global_resolved = resolve_tool_search_config(Some(&global));
    let providers = std::collections::HashMap::from([(
        "openai".to_string(),
        roder_config::ProviderConfig {
            tool_search: Some(provider),
            ..Default::default()
        },
    )]);
    let gpt54_ref = roder_api::ModelRef::roder("openai", "gpt-5.4");
    let models = std::collections::HashMap::from([(
        gpt54_ref.clone(),
        roder_config::ModelConfig {
            tool_search: Some(model),
            ..Default::default()
        },
    )]);
    let provider_resolved = resolve_provider_tool_search_configs(&providers);
    let model_resolved = resolve_model_tool_search_configs(&models);

    assert_eq!(
        global_resolved.mode,
        roder_api::inference::ToolSearchMode::Auto
    );
    assert_eq!(global_resolved.max_catalog_items, Some(100));
    assert!(global_resolved.include_mcp);
    assert!(global_resolved.include_skills);
    assert_eq!(
        provider_resolved.get("openai").unwrap().provider_variant,
        Some(roder_api::inference::ToolSearchProviderVariant::Bm25)
    );
    assert_eq!(
        provider_resolved.get("openai").unwrap().include_skills,
        Some(false)
    );
    assert_eq!(
        model_resolved.get(&gpt54_ref).unwrap().mode,
        Some(roder_api::inference::ToolSearchMode::ProviderNative)
    );
    assert_eq!(
        model_resolved.get(&gpt54_ref).unwrap().max_catalog_items,
        Some(25)
    );
}

#[test]
fn xiaomi_provider_slash_model_uses_exact_provider_ids() {
    let (provider, model) =
        resolve_provider_model(Some("xiaomi-mimo/mimo-v2.5-pro".to_string()), None);
    assert_eq!(provider, PROVIDER_XIAOMI_MIMO);
    assert_eq!(model.as_deref(), Some("mimo-v2.5-pro"));

    let (provider, model) = resolve_provider_model(
        Some("xiaomi-mimo-token-plan/mimo-v2.5-tts".to_string()),
        None,
    );
    assert_eq!(provider, PROVIDER_XIAOMI_MIMO_TOKEN_PLAN);
    assert_eq!(model.as_deref(), Some("mimo-v2.5-tts"));
}

#[test]
fn openrouter_provider_slash_model_preserves_provider_prefixed_model_id() {
    let (provider, model) =
        resolve_provider_model(Some("openrouter/x-ai/grok-4.6".to_string()), None);
    assert_eq!(provider, PROVIDER_OPENROUTER);
    assert_eq!(model.as_deref(), Some("x-ai/grok-4.6"));
}

#[test]
fn startup_repairs_unknown_default_provider_to_codex() {
    let repair = repair_unregistered_default_provider("cursor", &provider_keys_for_test(), &[])
        .expect("unknown provider should be repaired");

    assert_eq!(repair.provider, PROVIDER_CODEX);
    assert_eq!(repair.model, DEFAULT_MODEL_ID);
}

#[test]
fn startup_does_not_persist_builtin_provider_repair_for_missing_key() {
    let repair =
        repair_unregistered_default_provider(PROVIDER_OPENAI, &provider_keys_for_test(), &[])
            .expect("missing API key should fall back for this run");

    assert_eq!(repair.provider, PROVIDER_CODEX);
    assert!(!repair.persist);
}

#[test]
fn startup_accepts_custom_default_provider() {
    let repair = repair_unregistered_default_provider(
        "local-openai",
        &provider_keys_for_test(),
        &[CustomInferenceProviderConfig {
            id: "local-openai".to_string(),
            name: None,
            api_key: None,
            base_url: "http://localhost:11434/v1".to_string(),
            protocol: Default::default(),
            models: Vec::new(),
            context_window: None,
            tool_allowlist: Vec::new(),
            capabilities: Default::default(),
        }],
    );

    assert_eq!(repair, None);
}

#[test]
fn startup_accepts_claude_code_without_api_key() {
    let repair =
        repair_unregistered_default_provider(PROVIDER_CLAUDE_CODE, &provider_keys_for_test(), &[]);

    assert_eq!(repair, None);
}

#[test]
fn model_parallel_tool_call_config_keeps_only_explicit_overrides() {
    let custom_serial = roder_api::ModelRef::roder("openai", "custom-serial");
    let custom_default = roder_api::ModelRef::roder("openai", "custom-default");
    let models = std::collections::HashMap::from([
        (
            custom_serial.clone(),
            roder_config::ModelConfig {
                edit_tool: None,
                parallel_tool_calls: Some(false),
                tool_search: None,
            },
        ),
        (
            custom_default.clone(),
            roder_config::ModelConfig {
                edit_tool: Some("patch".to_string()),
                parallel_tool_calls: None,
                tool_search: None,
            },
        ),
    ]);

    let resolved = resolve_model_parallel_tool_calls(&models);

    assert_eq!(resolved.get(&custom_serial), Some(&false));
    assert!(!resolved.contains_key(&custom_default));
}

#[test]
fn custom_inference_providers_use_user_provider_base_urls() {
    let mut cfg = roder_config::Config::default();
    cfg.providers.insert(
        "local-openai".to_string(),
        roder_config::ProviderConfig {
            api_key: Some("secret".to_string()),
            base_url: Some("http://127.0.0.1:11434/v1".to_string()),
            ..roder_config::ProviderConfig::default()
        },
    );
    cfg.providers.insert(
        "opencode".to_string(),
        roder_config::ProviderConfig {
            api_key: Some("builtin".to_string()),
            base_url: Some("http://ignored.example/v1".to_string()),
            ..roder_config::ProviderConfig::default()
        },
    );

    let providers = custom_inference_providers(&cfg);

    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].id, "local-openai");
    assert_eq!(providers[0].api_key.as_deref(), Some("secret"));
    assert_eq!(providers[0].base_url, "http://127.0.0.1:11434/v1");
    assert_eq!(
        providers[0].protocol,
        roder_config::CustomProviderProtocol::Responses
    );
}
