use super::*;

#[tokio::test]
async fn providers_select_preserves_synthetic_model_ids() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let alias: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_SYNTHETIC.to_string(),
            model: Some("syn:large:text".to_string()),
            reasoning: Some("medium".to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(alias.provider, PROVIDER_SYNTHETIC);
    assert_eq!(alias.model, "syn:large:text");

    let concrete: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_SYNTHETIC.to_string(),
            model: Some("hf:zai-org/GLM-5.2".to_string()),
            reasoning: Some("medium".to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(concrete.provider, PROVIDER_SYNTHETIC);
    assert_eq!(concrete.model, "hf:zai-org/GLM-5.2");
}

#[tokio::test]
async fn providers_list_exposes_claude_code_models_without_api_key() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let claude_code = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CLAUDE_CODE)
        .expect("claude-code provider should be listed");
    assert_eq!(claude_code.auth_type, ProviderAuthType::None);
    let sonnet = claude_code
        .models
        .iter()
        .find(|model| model.id == "sonnet")
        .expect("claude-code sonnet model should be listed");
    assert_eq!(sonnet.context_window, Some(1_000_000));
    assert!(
        claude_code
            .models
            .iter()
            .any(|model| model.id == "claude-sonnet-4-6")
    );
    assert!(claude_code.capabilities.tool_calls);
    assert!(!claude_code.capabilities.structured_output);
}

#[tokio::test]
async fn providers_list_exposes_cursor_api_key_models() {
    let _guard = PROVIDER_TEST_LOCK.lock().await;
    let registry = build_default_registry(DefaultRegistryConfig {
        cursor_api_key: Some("secret-cursor-key".to_string()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let cursor = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CURSOR)
        .expect("cursor provider should be listed");
    assert_eq!(cursor.auth_type, ProviderAuthType::ApiKey);
    assert!(cursor.authenticated);
    assert!(cursor.models.iter().any(|model| model.id == "composer-2.5"));
    assert!(cursor.capabilities.tool_calls);
    assert!(!cursor.capabilities.structured_output);
}

#[tokio::test]
async fn providers_clear_removes_api_key() {
    let _provider_guard = PROVIDER_TEST_LOCK.lock().await;
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let temp_dir = std::env::temp_dir().join(format!("roder-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let _credentials = without_provider_credentials(&temp_dir);

    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let server = app_server(runtime).with_user_config_persistence();
    let client = LocalAppClient::new(Arc::new(server));

    // Initially cursor is not authenticated
    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let cursor = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CURSOR)
        .expect("cursor provider should be listed");
    assert!(!cursor.authenticated);

    // Configure it
    let configure_params = ProviderConfigureParams {
        provider: PROVIDER_CURSOR.to_string(),
        api_key: "secret-cursor-key".to_string(),
    };
    let configure_res: ProviderConfigureResult =
        rpc_expect_ok(&client, "providers/configure", configure_params).await;
    assert!(configure_res.authenticated);

    // Check providers list again to verify authenticated is true
    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let cursor = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CURSOR)
        .expect("cursor provider should be listed");
    assert!(cursor.authenticated);

    // Clear it
    let clear_params = ProviderClearParams {
        provider: PROVIDER_CURSOR.to_string(),
    };
    let clear_res: ProviderClearResult =
        rpc_expect_ok(&client, "providers/clear", clear_params).await;
    assert_eq!(clear_res.provider, PROVIDER_CURSOR);

    // Check providers list again to verify authenticated is false
    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    let cursor = providers
        .providers
        .iter()
        .find(|provider| provider.id == PROVIDER_CURSOR)
        .expect("cursor provider should be listed");
    assert!(!cursor.authenticated);

    // Clean up temp dir
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn auth_mutations_are_rejected_when_user_config_persistence_is_disabled() {
    let _guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let temp_dir = std::env::temp_dir().join(format!("roder-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(temp_dir.join("auth")).unwrap();
    let token_path = temp_dir.join("auth").join("codex.json");
    let token_contents = r#"{
      "type": "bearer",
      "refresh": "test-refresh",
      "access": "test-access",
      "expires": 9999999999999,
      "account_id": "acct_test"
    }"#;
    std::fs::write(&token_path, token_contents).unwrap();
    let _config_dir = EnvVarGuard::set("RODER_CONFIG_DIR", &temp_dir);

    let runtime = Arc::new(Runtime::fake().unwrap());
    let server = Arc::new(AppServer::new(runtime));
    let client = LocalAppClient::new(server);

    let logout_error = request_error(&client, "auth/codex/logout", None).await;
    assert!(
        logout_error
            .message
            .contains("auth persistence is disabled")
    );
    assert_eq!(
        std::fs::read_to_string(&token_path).unwrap(),
        token_contents
    );

    let login_error = request_error(&client, "auth/codex/login", None).await;
    assert!(login_error.message.contains("auth persistence is disabled"));

    let supergrok_logout_error = request_error(&client, "auth/supergrok/logout", None).await;
    assert!(
        supergrok_logout_error
            .message
            .contains("auth persistence is disabled")
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn supergrok_auth_status_is_exposed_through_app_server() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let status: ProviderAuthResult = request(&client, "auth/supergrok/status", None).await;
    if !status.signed_in {
        assert_eq!(status.account_id, None);
    }
}

#[tokio::test]
async fn provider_select_with_persistence_saves_selected_default_model_and_reasoning() {
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let temp_dir = std::env::temp_dir().join(format!(
        "roder-provider-select-default-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let _config_dir = EnvVarGuard::set("RODER_CONFIG_DIR", &temp_dir);

    let runtime = Arc::new(Runtime::fake().unwrap());
    let server = Arc::new(AppServer::new(runtime).with_user_config_persistence());
    let client = LocalAppClient::new(server);

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_MOCK.to_string(),
            model: Some("gpt-5.5".to_string()),
            reasoning: Some(REASONING_HIGH.to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "gpt-5.5");
    assert_eq!(selected.reasoning, REASONING_HIGH);

    let contents = std::fs::read_to_string(temp_dir.join("config.toml")).unwrap();
    assert!(contents.contains("backend = \"roder\""));
    assert!(contents.contains("provider = \"mock\""));
    assert!(contents.contains("model = \"roder/mock/gpt-5.5\""));
    assert!(contents.contains("reasoning = \"high\""));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn provider_select_with_persistence_saves_effective_reasoning_when_omitted() {
    let _provider_guard = PROVIDER_TEST_LOCK.lock().await;
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let temp_dir = std::env::temp_dir().join(format!(
        "roder-provider-select-effective-reasoning-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let _config_dir = EnvVarGuard::set("RODER_CONFIG_DIR", &temp_dir);

    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let server = Arc::new(AppServer::new(runtime).with_user_config_persistence());
    let client = LocalAppClient::new(server);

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
    assert_eq!(selected.reasoning, REASONING_MEDIUM);

    let contents = std::fs::read_to_string(temp_dir.join("config.toml")).unwrap();
    assert!(contents.contains("backend = \"roder\""));
    assert!(contents.contains("provider = \"codex\""));
    assert!(contents.contains("model = \"roder/codex/gpt-5.5\""));
    assert!(contents.contains("reasoning = \"medium\""));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
