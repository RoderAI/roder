use super::*;

#[tokio::test]
async fn settings_get_exposes_model_reasoning_and_policy_defaults() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                reasoning: Some(REASONING_HIGH.to_string()),
                policy_mode: PolicyMode::AcceptAll,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;

    assert_eq!(settings.default_provider, PROVIDER_MOCK);
    assert_eq!(settings.default_model, "gpt-5.5");
    assert_eq!(settings.default_reasoning, REASONING_HIGH);
    assert_eq!(settings.default_mode, PolicyMode::AcceptAll);
}

#[tokio::test]
async fn web_search_setting_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert_eq!(settings.web_search.mode, HostedWebSearchMode::Cached);
    assert_eq!(settings.default_mode, PolicyMode::Default);
    assert!(settings.file_backed_dynamic_context);
    // External provider router snapshot exposes every built-in provider.
    let provider_ids: Vec<&str> = settings
        .web_search
        .providers
        .iter()
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(
        provider_ids,
        vec!["firecrawl", "tavily", "perplexity", "parallel", "synthetic"]
    );

    let changed: SettingsSetWebSearchResult = rpc_expect_ok(
        &client,
        "settings/set_web_search",
        SettingsSetWebSearchParams {
            mode: HostedWebSearchMode::Live,
            external_provider: None,
            external_api_key: None,
            external_api_key_from_env: false,
        },
    )
    .await;
    assert_eq!(changed.web_search.mode, HostedWebSearchMode::Live);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert_eq!(settings.web_search.mode, HostedWebSearchMode::Live);
    assert_eq!(
        runtime.status().await.hosted_web_search.mode,
        HostedWebSearchMode::Live
    );
}

#[tokio::test]
async fn web_search_provider_applies_live_and_its_key_is_never_returned() {
    let _discovery = DISCOVERY_TEST_LOCK.lock().await;
    let _guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let dir = std::env::temp_dir().join(format!("roder-search-key-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let _config_dir = EnvVarGuard::set("RODER_CONFIG_DIR", &dir);
    let _key = EnvVarGuard::remove("FIRECRAWL_API_KEY");
    let _mode = EnvVarGuard::remove("RODER_WEB_SEARCH_MODE");
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = LocalAppClient::new(Arc::new(
        AppServer::new(runtime.clone()).with_user_config_persistence(),
    ));
    let search_tool = async || {
        let tools: ToolsListResult = request(&client, "tools/list", None).await;
        tools
            .tools
            .into_iter()
            .find(|tool| tool.name == "web_search")
            .map(|tool| tool.description)
    };
    assert_eq!(search_tool().await, None);

    // Neither a saved key nor the variable: nothing to switch to.
    for unusable in [
        serde_json::json!({ "external_provider": "firecrawl" }),
        serde_json::json!({
            "external_provider": "firecrawl",
            "external_api_key_from_env": true
        }),
    ] {
        let error = request_error(&client, "settings/set_web_search", Some(unusable)).await;
        assert!(error.message.contains("FIRECRAWL_API_KEY"), "{error:?}");
    }
    assert!(!dir.join("config.toml").exists());

    let changed: serde_json::Value = request(
        &client,
        "settings/set_web_search",
        Some(serde_json::json!({
            "external_provider": "firecrawl",
            "external_api_key": "fc-secret"
        })),
    )
    .await;
    assert_eq!(changed["web_search"]["external_provider"], "firecrawl");
    assert_eq!(changed["web_search"]["providers"][0]["configured"], true);
    assert!(!changed.to_string().contains("fc-secret"));
    let saved = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(saved.contains("api_key = \"fc-secret\""));
    assert!(search_tool().await.unwrap().contains("firecrawl"));
    assert_eq!(
        runtime.status().await.hosted_web_search.mode,
        HostedWebSearchMode::Disabled
    );

    for invalid in [
        serde_json::json!({ "external_api_key": "fc-other" }),
        serde_json::json!({ "external_provider": "firecrawl", "external_api_key": " " }),
    ] {
        let error = request_error(&client, "settings/set_web_search", Some(invalid)).await;
        assert_eq!(error.code, -32602);
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        saved
    );

    // The environment variable works once the saved key is out of the way.
    let _key = EnvVarGuard::set("FIRECRAWL_API_KEY", "fc-from-env");
    let changed: serde_json::Value = request(
        &client,
        "settings/set_web_search",
        Some(serde_json::json!({
            "external_provider": "firecrawl",
            "external_api_key_from_env": true
        })),
    )
    .await;
    let firecrawl = &changed["web_search"]["providers"][0];
    assert_eq!(firecrawl["api_key_env"], "FIRECRAWL_API_KEY");
    assert_eq!(firecrawl["api_key_env_set"], true);
    assert_eq!(firecrawl["api_key_saved"], false);
    assert!(!changed.to_string().contains("fc-from-env"));
    let saved = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(!saved.contains("fc-"), "{saved}");
    assert!(search_tool().await.is_some());

    let changed: serde_json::Value = request(
        &client,
        "settings/set_web_search",
        Some(serde_json::json!({ "mode": "live" })),
    )
    .await;
    assert_eq!(changed["web_search"]["external_enabled"], false);
    assert_eq!(search_tool().await, None);
    assert_eq!(
        runtime.status().await.hosted_web_search.mode,
        HostedWebSearchMode::Live
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn search_index_setting_can_be_set_and_observed() {
    let _guard = SEARCH_INDEX_TEST_LOCK.lock().await;
    roder_search::set_search_index_enabled(true);
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(settings.search_index.enabled);

    let changed: SettingsSetSearchIndexResult = rpc_expect_ok(
        &client,
        "settings/set_search_index",
        SettingsSetSearchIndexParams { enabled: false },
    )
    .await;
    assert!(!changed.search_index.enabled);
    assert!(!roder_search::search_index_enabled());

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.search_index.enabled);
    roder_search::set_search_index_enabled(true);
}

#[tokio::test]
async fn shell_setting_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.shell.shell.trim().is_empty());
    assert!(settings.shell.options.contains(&"zsh".to_string()));
    assert!(settings.shell.options.contains(&"bash".to_string()));

    let changed: SettingsSetShellResult = rpc_expect_ok(
        &client,
        "settings/set_shell",
        SettingsSetShellParams {
            shell: "bash".to_string(),
        },
    )
    .await;
    assert_eq!(changed.shell.shell, "bash");

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert_eq!(settings.shell.shell, "bash");
    assert_eq!(runtime.status().await.command_shell, "bash");
}

#[tokio::test]
async fn settings_file_backed_dynamic_context_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());

    let changed: SettingsSetFileBackedDynamicContextResult = rpc_expect_ok(
        &client,
        "settings/set_file_backed_dynamic_context",
        SettingsSetFileBackedDynamicContextParams { enabled: false },
    )
    .await;
    assert!(!changed.enabled);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.file_backed_dynamic_context);
    assert!(!runtime.status().await.file_backed_dynamic_context);
}

#[tokio::test]
async fn settings_default_mode_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());
    let mut events = client.subscribe_events();

    let changed: SettingsSetDefaultModeResult = rpc_expect_ok(
        &client,
        "settings/set_default_mode",
        SettingsSetDefaultModeParams {
            mode: PolicyMode::AcceptAll,
        },
    )
    .await;
    assert_eq!(changed.default_mode, PolicyMode::AcceptAll);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert_eq!(settings.default_mode, PolicyMode::AcceptAll);
    assert_eq!(runtime.status().await.policy_mode, PolicyMode::AcceptAll);

    let mut saw_mode_changed = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::PolicyModeChanged(event) = envelope.event {
            saw_mode_changed = event.new_mode == PolicyMode::AcceptAll;
            break;
        }
    }
    assert!(saw_mode_changed);
}

#[tokio::test]
async fn thread_policy_mode_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let state: ThreadStateResult = request(&client, "thread/state", None).await;
    assert_eq!(state.mode, PolicyMode::Default);

    let changed: ThreadSetModeResult = rpc_expect_ok(
        &client,
        "thread/set_mode",
        ThreadSetModeParams {
            thread_id: None,
            mode: PolicyMode::Bypass,
            reason: Some("test".to_string()),
        },
    )
    .await;
    assert_eq!(changed.mode, PolicyMode::Bypass);

    let state: ThreadStateResult = request(&client, "thread/state", None).await;
    assert_eq!(state.mode, PolicyMode::Bypass);

    let mut saw_mode_changed = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::PolicyModeChanged(event) = envelope.event {
            saw_mode_changed = event.new_mode == PolicyMode::Bypass;
            break;
        }
    }
    assert!(saw_mode_changed);
}

#[tokio::test]
async fn thread_agent_swarm_mode_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    // Off by default.
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.agent_swarm_mode);

    let changed: ThreadSetAgentSwarmModeResult = rpc_expect_ok(
        &client,
        "thread/set_agent_swarm_mode",
        ThreadSetAgentSwarmModeParams {
            enabled: true,
            trigger: roder_api::subagents::AgentSwarmModeTrigger::Manual,
            thread_id: None,
        },
    )
    .await;
    assert!(changed.enabled);

    // Observable through settings/get.
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(settings.agent_swarm_mode);

    // And emits an AgentSwarmModeChanged event.
    let mut saw_changed = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::AgentSwarmModeChanged(event) = envelope.event {
            saw_changed = event.enabled;
            break;
        }
    }
    assert!(saw_changed);

    // And reaches remote app-server clients as an `agentSwarm/modeChanged`
    // notification so any SDK/remote client can observe the swarm-mode toggle.
    let notification =
        wait_for_notification(&mut notifications, "agentSwarm/modeChanged", None).await;
    assert_eq!(notification.params["enabled"], serde_json::json!(true));

    // Toggling off round-trips.
    let changed: ThreadSetAgentSwarmModeResult = rpc_expect_ok(
        &client,
        "thread/set_agent_swarm_mode",
        ThreadSetAgentSwarmModeParams {
            enabled: false,
            trigger: roder_api::subagents::AgentSwarmModeTrigger::Manual,
            thread_id: None,
        },
    )
    .await;
    assert!(!changed.enabled);
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.agent_swarm_mode);
}

#[tokio::test]
async fn thread_agent_swarm_mode_is_scoped_per_thread() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());

    // A `threadId` scopes the toggle to that thread; the result echoes it and the
    // emitted event carries the real thread id (not the global "runtime").
    let changed: ThreadSetAgentSwarmModeResult = rpc_expect_ok(
        &client,
        "thread/set_agent_swarm_mode",
        ThreadSetAgentSwarmModeParams {
            enabled: true,
            trigger: roder_api::subagents::AgentSwarmModeTrigger::Manual,
            thread_id: Some("thread-a".to_string()),
        },
    )
    .await;
    assert!(changed.enabled);
    assert_eq!(changed.thread_id.as_deref(), Some("thread-a"));

    // The override is observable on the runtime for thread-a only; another
    // thread still follows the (off) global default, and the global
    // `settings/get` snapshot is unchanged.
    assert!(
        runtime
            .effective_agent_swarm_mode_for_thread("thread-a")
            .await
    );
    assert!(
        !runtime
            .effective_agent_swarm_mode_for_thread("thread-b")
            .await
    );
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(
        !settings.agent_swarm_mode,
        "a per-thread toggle must not change the global default"
    );
}

#[tokio::test]
async fn thread_ultra_mode_can_be_set_and_observed() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.ultra_mode);

    let changed: ThreadSetUltraModeResult = rpc_expect_ok(
        &client,
        "thread/set_ultra_mode",
        ThreadSetUltraModeParams {
            enabled: true,
            trigger: roder_api::subagents::UltraModeTrigger::Manual,
            thread_id: None,
        },
    )
    .await;
    assert!(changed.enabled);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(settings.ultra_mode);

    let mut saw_changed = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::UltraModeChanged(event) = envelope.event {
            saw_changed = event.enabled;
            break;
        }
    }
    assert!(saw_changed);

    let notification = wait_for_notification(&mut notifications, "ultra/modeChanged", None).await;
    assert_eq!(notification.params["enabled"], serde_json::json!(true));

    let changed: ThreadSetUltraModeResult = rpc_expect_ok(
        &client,
        "thread/set_ultra_mode",
        ThreadSetUltraModeParams {
            enabled: false,
            trigger: roder_api::subagents::UltraModeTrigger::Manual,
            thread_id: None,
        },
    )
    .await;
    assert!(!changed.enabled);
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(!settings.ultra_mode);
}

#[tokio::test]
async fn thread_ultra_mode_is_scoped_per_thread() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());

    let changed: ThreadSetUltraModeResult = rpc_expect_ok(
        &client,
        "thread/set_ultra_mode",
        ThreadSetUltraModeParams {
            enabled: true,
            trigger: roder_api::subagents::UltraModeTrigger::Manual,
            thread_id: Some("thread-a".to_string()),
        },
    )
    .await;
    assert!(changed.enabled);
    assert_eq!(changed.thread_id.as_deref(), Some("thread-a"));

    assert!(runtime.effective_ultra_mode_for_thread("thread-a").await);
    assert!(!runtime.effective_ultra_mode_for_thread("thread-b").await);
    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert!(
        !settings.ultra_mode,
        "a per-thread toggle must not change the global default"
    );
}
