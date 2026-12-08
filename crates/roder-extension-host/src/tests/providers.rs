#[cfg(feature = "fireworks")]
use roder_api::catalog::PROVIDER_FIREWORKS;
#[cfg(feature = "xai")]
use roder_api::catalog::PROVIDER_SUPERGROK;
use roder_api::catalog::{
    PROVIDER_ANTHROPIC, PROVIDER_BEDROCK, PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_VERTEX,
    PROVIDER_XAI,
};
#[cfg(all(
    feature = "vertex",
    feature = "opencode",
    feature = "fireworks",
    feature = "cursor",
    feature = "xiaomi-mimo"
))]
use roder_api::catalog::{
    PROVIDER_CODEX, PROVIDER_CURSOR, PROVIDER_MOCK, PROVIDER_OPENCODE, PROVIDER_OPENCODE_GO,
    PROVIDER_OPENROUTER, PROVIDER_RODER_CLOUD,
};
#[cfg(feature = "xiaomi-mimo")]
use roder_api::catalog::{PROVIDER_XIAOMI_MIMO, PROVIDER_XIAOMI_MIMO_TOKEN_PLAN};
use roder_api::inference::InferenceProviderContext;

#[cfg(any(feature = "synthetic", feature = "deepseek", feature = "hopper"))]
use crate::test_config;
use crate::{CustomInferenceProviderConfig, DefaultRegistryConfig, build_default_registry};

#[cfg(all(
    feature = "vertex",
    feature = "opencode",
    feature = "fireworks",
    feature = "cursor",
    feature = "xiaomi-mimo"
))]
#[test]
fn default_registry_with_keys_has_roder_provider_ids() {
    use roder_api::policy_mode::PolicyMode;
    use roder_ext_github_review::GithubReviewConfig;
    use roder_ext_openai_responses::OpenRouterRouting;

    use crate::{
        DefaultNotificationsConfig, ExtraExtensions, InferenceProviderSelection, SessionStoreConfig,
    };

    let registry = build_default_registry(DefaultRegistryConfig {
        inference_providers: vec![
            InferenceProviderSelection::Anthropic,
            InferenceProviderSelection::OpenAi,
            InferenceProviderSelection::Gemini,
            InferenceProviderSelection::Vertex,
            InferenceProviderSelection::Bedrock,
            InferenceProviderSelection::Xai,
        ],
        openai_api_key: Some("openai".to_string()),
        openai_service_tier: None,
        openai_speech_api_key: None,
        google_speech_access_token: None,
        google_speech_api_key: None,
        google_speech_project_id: None,
        google_speech_location: None,
        anthropic_api_key: Some("anthropic".to_string()),
        claude_code_cli_path: None,
        claude_code_permission_mode: None,
        claude_code_setting_sources: None,
        gemini_api_key: Some("gemini".to_string()),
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
        xai_api_key: Some("xai".to_string()),
        xai_base_url: None,
        opencode_api_key: Some("opencode".to_string()),
        opencode_base_url: None,
        opencode_project_id: None,
        opencode_go_api_key: Some("opencode-go".to_string()),
        opencode_go_base_url: None,
        opencode_go_project_id: None,
        openrouter_api_key: Some("openrouter".to_string()),
        openrouter_base_url: None,
        openrouter_http_referer: None,
        openrouter_app_title: None,
        openrouter_routing: OpenRouterRouting::default(),
        fireworks_api_key: Some("fireworks".to_string()),
        fireworks_base_url: None,
        roder_cloud_api_key: Some("roder_test".to_string()),
        roder_cloud_base_url: None,
        roder_cloud_web_url: None,
        cursor_api_key: Some("cursor".to_string()),
        cursor_access_token: None,
        cursor_agent_service_url: None,
        cursor_backend_base_url: None,
        xiaomi_mimo_api_key: Some("mimo".to_string()),
        xiaomi_mimo_base_url: None,
        xiaomi_mimo_token_plan_api_key: Some("tp-mimo".to_string()),
        xiaomi_mimo_token_plan_base_url: Some(
            "https://token-plan-cn.xiaomimimo.com/v1".to_string(),
        ),
        kimi_code_api_key: None,
        kimi_code_base_url: None,
        synthetic_api_key: None,
        synthetic_base_url: None,
        deepseek_api_key: None,
        deepseek_base_url: None,
        hopper_api_key: None,
        hopper_base_url: None,
        custom_inference_providers: Vec::new(),
        thread_dir: None,
        session_store: SessionStoreConfig::Jsonl,
        workspace: None,
        tool_path_scope: roder_tools::ToolPathScope::default(),
        command_shell: "bash".to_string(),
        web_search: None,
        subagents: None,
        zerolang: None,
        browser_use: None,
        cua: None,
        policy_mode: PolicyMode::Default,
        notifications: DefaultNotificationsConfig::default(),
        remote_runner_destination: None,
        inference_router: None,
        extra_extensions: ExtraExtensions::default(),
        process_extensions: Vec::new(),
        github_review: GithubReviewConfig::default(),
        data_dir: None,
        memory: true,
        knowledge: true,
        code_index: true,
    })
    .unwrap();
    for provider in [
        PROVIDER_MOCK,
        PROVIDER_OPENAI,
        PROVIDER_CODEX,
        roder_api::catalog::PROVIDER_CLAUDE_CODE,
        PROVIDER_ANTHROPIC,
        PROVIDER_GEMINI,
        PROVIDER_VERTEX,
        PROVIDER_BEDROCK,
        PROVIDER_SUPERGROK,
        PROVIDER_XAI,
        PROVIDER_OPENCODE,
        PROVIDER_OPENCODE_GO,
        PROVIDER_OPENROUTER,
        PROVIDER_FIREWORKS,
        PROVIDER_RODER_CLOUD,
        PROVIDER_CURSOR,
        PROVIDER_XIAOMI_MIMO,
        PROVIDER_XIAOMI_MIMO_TOKEN_PLAN,
    ] {
        assert!(
            registry.inference_engine(provider).is_some(),
            "missing {provider}"
        );
    }
}

#[test]
fn default_registry_installs_custom_openai_compatible_providers() {
    let registry = build_default_registry(DefaultRegistryConfig {
        custom_inference_providers: vec![CustomInferenceProviderConfig {
            id: "local-openai".to_string(),
            name: Some("Local OpenAI".to_string()),
            api_key: None,
            base_url: "http://127.0.0.1:8080".to_string(),
            protocol: Default::default(),
            models: Vec::new(),
            context_window: None,
            tool_allowlist: Vec::new(),
            capabilities: Default::default(),
        }],
        ..DefaultRegistryConfig::default()
    })
    .unwrap();

    let provider = registry
        .inference_engine("local-openai")
        .expect("custom provider should be registered");
    let metadata = provider.metadata();
    assert_eq!(metadata.name, "Local OpenAI");
    assert_eq!(metadata.auth_configured, Some(false));
}

#[tokio::test]
async fn default_registry_installs_custom_chat_completions_provider() {
    let registry = build_default_registry(DefaultRegistryConfig {
        custom_inference_providers: vec![CustomInferenceProviderConfig {
            id: "local-chat".into(),
            name: Some("Local Chat".into()),
            api_key: Some("test-key".into()),
            base_url: "http://127.0.0.1:8080/v1".into(),
            protocol: roder_config::CustomProviderProtocol::ChatCompletions,
            models: vec!["my/model".into()],
            context_window: Some(16_384),
            tool_allowlist: vec!["read_file".into()],
            capabilities: Default::default(),
        }],
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let engine = registry.inference_engine("local-chat").unwrap();
    assert_eq!(engine.metadata().name, "Local Chat");
    assert_eq!(engine.metadata().auth_configured, Some(true));
    assert!(engine.capabilities().tool_calls);
    assert!(!engine.capabilities().image_input);
    let models = engine
        .list_models(InferenceProviderContext {
            provider_id: "local-chat",
        })
        .await
        .unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "my/model");
    assert_eq!(models[0].context_window, Some(16_384));
}

#[cfg(feature = "xiaomi-mimo")]
#[test]
fn default_registry_installs_xiaomi_speech_synthesis_surfaces_without_keys() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(registry.inference_engine(PROVIDER_XIAOMI_MIMO).is_some());
    assert!(
        registry
            .inference_engine(PROVIDER_XIAOMI_MIMO_TOKEN_PLAN)
            .is_some()
    );
    assert!(registry.speech_synthesizer(PROVIDER_XIAOMI_MIMO).is_some());
    assert!(
        registry
            .speech_synthesizer(PROVIDER_XIAOMI_MIMO_TOKEN_PLAN)
            .is_some()
    );
}

#[cfg(feature = "xai")]
#[test]
fn default_registry_exposes_supergrok_without_xai_api_key() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(registry.inference_engine(PROVIDER_SUPERGROK).is_some());
    assert!(registry.inference_engine(PROVIDER_XAI).is_none());
}

#[cfg(feature = "kimi-code")]
#[test]
fn default_registry_exposes_kimi_code_without_api_key() {
    use roder_api::catalog::PROVIDER_KIMI_CODE;

    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(registry.inference_engine(PROVIDER_KIMI_CODE).is_some());
}

#[cfg(feature = "fireworks")]
#[test]
fn default_registry_exposes_fireworks_without_api_key() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let engine = registry
        .inference_engine(PROVIDER_FIREWORKS)
        .expect("fireworks provider should be registered offline");

    assert_eq!(engine.metadata().auth_configured, Some(false));
    assert_eq!(
        engine.metadata().auth_label.as_deref(),
        Some("FIREWORKS_API_KEY")
    );
}

#[cfg(feature = "synthetic")]
#[test]
fn default_registry_installs_synthetic_provider_without_credentials() {
    use roder_api::catalog::PROVIDER_SYNTHETIC;
    if test_config::run_in_child(
        "tests::providers::default_registry_installs_synthetic_provider_without_credentials",
        false,
    ) {
        return;
    }

    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let engine = registry
        .inference_engine(PROVIDER_SYNTHETIC)
        .expect("synthetic provider registered without credentials");

    let metadata = engine.metadata();
    assert_eq!(metadata.name, "Synthetic");
    assert_eq!(metadata.auth_configured, Some(false));
}

#[cfg(feature = "synthetic")]
#[test]
fn default_registry_synthetic_provider_reports_configured_with_key() {
    use roder_api::catalog::PROVIDER_SYNTHETIC;

    let registry = build_default_registry(DefaultRegistryConfig {
        synthetic_api_key: Some("syn-secret".to_string()),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let engine = registry.inference_engine(PROVIDER_SYNTHETIC).unwrap();
    assert_eq!(engine.metadata().auth_configured, Some(true));
}

#[cfg(feature = "deepseek")]
#[test]
fn default_registry_installs_deepseek_provider_without_credentials() {
    use roder_api::catalog::PROVIDER_DEEPSEEK;
    if test_config::run_in_child(
        "tests::providers::default_registry_installs_deepseek_provider_without_credentials",
        false,
    ) {
        return;
    }

    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let engine = registry
        .inference_engine(PROVIDER_DEEPSEEK)
        .expect("deepseek provider registered without credentials");

    let metadata = engine.metadata();
    assert_eq!(metadata.name, "DeepSeek Platform");
    assert_eq!(metadata.auth_configured, Some(false));
    assert_eq!(metadata.auth_label.as_deref(), Some("DEEPSEEK_API_KEY"));
}

#[cfg(feature = "deepseek")]
#[test]
fn default_registry_deepseek_provider_reports_configured_with_key() {
    use roder_api::catalog::PROVIDER_DEEPSEEK;

    let registry = build_default_registry(DefaultRegistryConfig {
        deepseek_api_key: Some("ds-secret".to_string()),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let engine = registry.inference_engine(PROVIDER_DEEPSEEK).unwrap();
    assert_eq!(engine.metadata().auth_configured, Some(true));
}

#[cfg(feature = "hopper")]
#[test]
fn default_registry_installs_hopper_provider_without_credentials() {
    use roder_api::catalog::PROVIDER_HOPPER;
    if test_config::run_in_child(
        "tests::providers::default_registry_installs_hopper_provider_without_credentials",
        false,
    ) {
        return;
    }

    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let engine = registry
        .inference_engine(PROVIDER_HOPPER)
        .expect("hopper provider registered without credentials");

    let metadata = engine.metadata();
    assert_eq!(metadata.name, "Hopper");
    assert_eq!(metadata.auth_configured, Some(false));
    assert_eq!(metadata.auth_label.as_deref(), Some("HOPPER_API_KEY"));
}

#[cfg(feature = "hopper")]
#[test]
fn default_registry_hopper_provider_reports_configured_with_key() {
    use roder_api::catalog::PROVIDER_HOPPER;

    let registry = build_default_registry(DefaultRegistryConfig {
        hopper_api_key: Some("sk_hopper_secret".to_string()),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let engine = registry.inference_engine(PROVIDER_HOPPER).unwrap();
    assert_eq!(engine.metadata().auth_configured, Some(true));
}

#[cfg(all(feature = "vertex", feature = "bedrock"))]
#[test]
fn declared_providers_register_without_keys_and_report_unauthenticated() {
    use crate::InferenceProviderSelection;

    let registry = build_default_registry(DefaultRegistryConfig {
        inference_providers: vec![
            InferenceProviderSelection::Anthropic,
            InferenceProviderSelection::OpenAi,
            InferenceProviderSelection::Gemini,
            InferenceProviderSelection::Vertex,
            InferenceProviderSelection::Bedrock,
            InferenceProviderSelection::Xai,
        ],
        ..DefaultRegistryConfig::default()
    })
    .unwrap();

    for provider in [
        PROVIDER_ANTHROPIC,
        PROVIDER_OPENAI,
        PROVIDER_GEMINI,
        PROVIDER_VERTEX,
        PROVIDER_BEDROCK,
        PROVIDER_XAI,
    ] {
        let engine = registry
            .inference_engine(provider)
            .unwrap_or_else(|| panic!("declared provider {provider} should register"));
        assert_eq!(
            engine.metadata().auth_configured,
            Some(false),
            "{provider} should report missing auth"
        );
    }
}

#[test]
fn undeclared_providers_stay_unregistered_even_with_keys() {
    let registry = build_default_registry(DefaultRegistryConfig {
        openai_api_key: Some("openai".to_string()),
        openai_service_tier: None,
        anthropic_api_key: Some("anthropic".to_string()),
        gemini_api_key: Some("gemini".to_string()),
        vertex_credentials_json: Some("{}".to_string()),
        bedrock_bearer_token: Some("bedrock".to_string()),
        xai_api_key: Some("xai".to_string()),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();

    for provider in [
        PROVIDER_ANTHROPIC,
        PROVIDER_OPENAI,
        PROVIDER_GEMINI,
        PROVIDER_VERTEX,
        PROVIDER_BEDROCK,
        PROVIDER_XAI,
    ] {
        assert!(
            registry.inference_engine(provider).is_none(),
            "undeclared provider {provider} must not register"
        );
    }
}
