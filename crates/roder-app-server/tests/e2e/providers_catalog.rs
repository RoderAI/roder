use super::*;

#[tokio::test]
async fn providers_list_exposes_xai_and_supergrok_auth_metadata() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(DefaultRegistryConfig {
        inference_providers: vec![InferenceProviderSelection::Xai],
        xai_api_key: Some("secret-xai-key".to_string()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let xai = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_XAI)
        .expect("xai provider should be listed when an API key is configured");
    assert_eq!(xai.auth_type, ProviderAuthType::ApiKey);
    assert!(xai.authenticated);
    assert!(xai.models.iter().any(|model| model.id == "grok-4.3"));

    let supergrok = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_SUPERGROK)
        .expect("supergrok provider should be listed");
    assert_eq!(supergrok.auth_type, ProviderAuthType::OAuth);
    assert!(supergrok.models.iter().any(|model| model.id == "grok-4.6"));
    assert!(
        supergrok
            .models
            .iter()
            .any(|model| model.id == "grok-composer-2.5-fast")
    );
}

#[tokio::test]
async fn providers_list_exposes_current_codex_subscription_roster_and_ultra_selection() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let codex = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CODEX)
        .expect("codex provider should be listed");
    assert_eq!(
        codex
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "gpt-6.3-astra",
            "gpt-6.2-sol",
            "gpt-6.1-terra",
            "gpt-6.1-sol",
            "gpt-6-luna",
        ]
    );

    assert!(
        codex.models[0]
            .supported_reasoning
            .iter()
            .any(|option| option.effort == "persistent")
    );
    let persistent: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_CODEX.to_string(),
            model: Some("gpt-6.3-astra".into()),
            reasoning: Some("persistent".into()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(persistent.reasoning, "persistent");

    let terra = codex
        .models
        .iter()
        .find(|model| model.id == "gpt-6.1-terra")
        .expect("gpt-6.1-terra should be listed");
    assert_eq!(
        terra
            .supported_reasoning
            .iter()
            .map(|effort| effort.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ]
    );

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_CODEX.to_string(),
            model: Some("gpt-5.6-sol".to_string()),
            reasoning: Some(REASONING_ULTRA.to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.provider, PROVIDER_CODEX);
    assert_eq!(selected.model, "gpt-5.6-sol");
    assert_eq!(selected.reasoning, REASONING_ULTRA);
}

#[tokio::test]
async fn providers_select_opencode_non_reasoning_model_preserves_reasoning_preference() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(DefaultRegistryConfig {
        opencode_api_key: Some("secret-opencode-key".to_string()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(
        Runtime::new(
            registry,
            RuntimeConfig {
                reasoning: Some("high".to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_OPENCODE.to_string(),
            model: Some("big-pickle".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.provider, PROVIDER_OPENCODE);
    assert_eq!(selected.model, "big-pickle");
    assert_eq!(selected.reasoning, "none");

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_CODEX.to_string(),
            model: Some("gpt-5.5".to_string()),
            reasoning: None,
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.provider, PROVIDER_CODEX);
    assert_eq!(selected.model, "gpt-5.5");
    assert_eq!(selected.reasoning, "high");
}

#[tokio::test]
async fn providers_list_separates_opencode_zen_and_go_models() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let cache_path = std::env::temp_dir().join(format!(
        "roder-opencode-provider-list-e2e-{}.json",
        uuid::Uuid::new_v4()
    ));
    let _models_cache = EnvVarGuard::set("RODER_MODELS_CACHE_PATH", &cache_path);
    let registry = build_default_registry(DefaultRegistryConfig {
        opencode_api_key: Some("secret-opencode-key".to_string()),
        opencode_go_api_key: Some("secret-opencode-go-key".to_string()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let zen = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_OPENCODE)
        .expect("opencode provider should be listed");
    assert!(zen.models.iter().any(|model| model.id == "big-pickle"));
    assert!(!zen.models.iter().any(|model| model.id == "kimi-k2.6"));

    let go = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_OPENCODE_GO)
        .expect("opencode-go provider should be listed");
    assert!(go.models.iter().any(|model| model.id == "kimi-k2.6"));
    assert!(!go.models.iter().any(|model| model.id == "big-pickle"));
}

#[tokio::test]
async fn providers_list_exposes_openrouter_grok_46_model_without_auth() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let cache_path = std::env::temp_dir().join(format!(
        "roder-openrouter-provider-list-e2e-{}.json",
        uuid::Uuid::new_v4()
    ));
    let _models_cache = EnvVarGuard::set("RODER_MODELS_CACHE_PATH", &cache_path);
    let config_dir = std::env::temp_dir().join(format!("roder-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&config_dir).unwrap();
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let _credentials = without_provider_credentials(&config_dir);
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let openrouter = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_OPENROUTER)
        .expect("openrouter provider should be listed");
    assert_eq!(openrouter.auth_type, ProviderAuthType::ApiKey);
    assert!(!openrouter.authenticated);
    assert!(
        openrouter
            .models
            .iter()
            .any(|model| model.id == "x-ai/grok-4.6")
    );
}

#[tokio::test]
async fn providers_list_exposes_fireworks_account_scoped_model_without_auth() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let cache_path = std::env::temp_dir().join(format!(
        "roder-fireworks-provider-list-e2e-{}.json",
        uuid::Uuid::new_v4()
    ));
    let _models_cache = EnvVarGuard::set("RODER_MODELS_CACHE_PATH", &cache_path);
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let fireworks = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_FIREWORKS)
        .expect("fireworks provider should be listed");
    assert_eq!(fireworks.auth_type, ProviderAuthType::ApiKey);
    assert!(!fireworks.authenticated);
    assert!(fireworks.models.iter().any(|model| {
        model.id == "accounts/fireworks/models/qwen3-235b-a22b" && model.name == "Qwen3 235B A22B"
    }));
}

#[tokio::test]
async fn providers_list_exposes_roder_cloud_free_model_without_auth() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let roder_cloud = providers
        .providers
        .iter()
        .find(|provider| provider.id == roder_api::catalog::PROVIDER_RODER_CLOUD)
        .expect("roder-cloud provider should be listed");
    assert_eq!(roder_cloud.auth_type, ProviderAuthType::ApiKey);
    assert!(!roder_cloud.authenticated);
    assert!(
        roder_cloud
            .models
            .iter()
            .any(|model| model.id == "roder.cloud/free")
    );
}

#[tokio::test]
async fn providers_select_preserves_openrouter_slash_bearing_model_id() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_OPENROUTER.to_string(),
            model: Some("x-ai/grok-4.6".to_string()),
            reasoning: Some("high".to_string()),
            thread_id: None,
        },
    )
    .await;

    assert_eq!(selected.provider, PROVIDER_OPENROUTER);
    assert_eq!(selected.model, "x-ai/grok-4.6");
    assert_eq!(selected.reasoning, "high");
}

#[tokio::test]
async fn providers_select_preserves_fireworks_account_scoped_model_id() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_FIREWORKS.to_string(),
            model: Some("accounts/fireworks/models/qwen3-235b-a22b".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: None,
        },
    )
    .await;

    assert_eq!(selected.provider, PROVIDER_FIREWORKS);
    assert_eq!(selected.model, "accounts/fireworks/models/qwen3-235b-a22b");
    assert_eq!(selected.reasoning, "none");
}

#[tokio::test]
async fn providers_list_exposes_synthetic_alias_models_without_auth() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let temp_dir = std::env::temp_dir().join(format!(
        "roder-synthetic-provider-list-e2e-config-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let _config_dir = EnvVarGuard::set("RODER_CONFIG_DIR", &temp_dir);
    let cache_path = std::env::temp_dir().join(format!(
        "roder-synthetic-provider-list-e2e-{}.json",
        uuid::Uuid::new_v4()
    ));
    let _models_cache = EnvVarGuard::set("RODER_MODELS_CACHE_PATH", &cache_path);
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let synthetic = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_SYNTHETIC)
        .expect("synthetic provider should be listed");
    assert_eq!(synthetic.auth_type, ProviderAuthType::ApiKey);
    assert!(!synthetic.authenticated);
    assert!(
        synthetic
            .models
            .iter()
            .any(|model| model.id == "syn:large:text" && model.name == "Synthetic Large (Text)")
    );
    assert!(
        synthetic
            .models
            .iter()
            .any(|model| model.id == "syn:large:vision")
    );
    assert!(
        synthetic
            .models
            .iter()
            .any(|model| model.id == "hf:zai-org/GLM-5.2"),
        "synthetic provider should list the always-on GLM-5.2 model"
    );
    assert!(
        synthetic
            .models
            .iter()
            .any(|model| model.id == "hf:MiniMaxAI/MiniMax-M3"),
        "synthetic provider should list the always-on MiniMax-M3 model"
    );
}
