use super::*;

#[tokio::test]
async fn providers_list_exposes_auto_options_separately_from_real_providers() {
    let contexts = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.inference_router(Arc::new(TestRoutingOptionRouter::new(contexts)));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                inference_router: RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some("test-router".to_string()),
                },
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;

    assert_eq!(providers.routing_options.len(), 1);
    assert_eq!(providers.routing_options[0].id, "test-router:coding");
    assert_eq!(providers.routing_options[0].label, "Auto: Coding");
    assert_eq!(
        providers.routing_options[0].baseline.provider,
        PROVIDER_MOCK
    );
    assert_eq!(providers.routing_options[0].baseline.model, "mock");
    assert!(matches!(
        providers.selection_mode,
        Some(ModelSelectionMode::Manual { .. })
    ));
    assert!(
        providers
            .providers
            .iter()
            .all(|provider| provider.id != "auto")
    );
    assert!(providers.providers.iter().all(|provider| {
        provider
            .models
            .iter()
            .all(|model| !model.id.eq_ignore_ascii_case("auto"))
    }));
}

#[tokio::test]
async fn providers_list_hides_auto_options_when_routing_is_disabled() {
    let contexts = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.inference_router(Arc::new(TestRoutingOptionRouter::new(contexts)));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let client = start_server_with(runtime);

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;

    assert!(providers.routing_options.is_empty());
}

#[tokio::test]
async fn model_select_reads_previous_selection_without_loading_history() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(FailingThreadStoreFactory));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let client = start_server_with(runtime);

    let selected: ModelSelectResult = rpc_expect_ok(
        &client,
        "model/select",
        ModelSelectParams {
            selection: ModelSelectChoice::Manual {
                backend: None,
                provider: PROVIDER_MOCK.to_string(),
                model: Some("gpt-5.5".to_string()),
                reasoning: Some("medium".to_string()),
            },
            thread_id: Some("metadata-only-thread".to_string()),
        },
    )
    .await;

    assert_eq!(selected.backend, roder_api::BACKEND_RODER);
    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "gpt-5.5");
    assert!(
        selected
            .model_switch_summary
            .unwrap()
            .contains("previous profile roder/mock/mock")
    );
}

#[tokio::test]
async fn model_select_auto_stores_auto_mode_and_routes_next_turn() {
    let contexts = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.inference_router(Arc::new(TestRoutingOptionRouter::new(contexts.clone())));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-app-server-auto-selection-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                inference_router: RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some("test-router".to_string()),
                },
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let thread_start = start_thread(&client).await;

    let selected: ModelSelectResult = rpc_expect_ok(
        &client,
        "model/select",
        ModelSelectParams {
            selection: ModelSelectChoice::Auto {
                option_id: "test-router:coding".to_string(),
            },
            thread_id: Some(thread_start.thread.id.clone()),
        },
    )
    .await;

    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "mock");
    assert!(matches!(
        selected.selection_mode,
        ModelSelectionMode::Auto { ref option_id, .. } if option_id == "test-router:coding"
    ));

    let turn: TurnStartResult = rpc_expect_ok(
        &client,
        "turn/start",
        TurnStartParams {
            thread_id: thread_start.thread.id.clone(),
            input: text_input("find refactor opportunities"),
            prompt: None,
            service_tier: None,
            supports_a2ui: false,
            developer_context: None,
            mcp_auth_token: None,
            model_provider: None,
            model: None,
            reasoning: None,
            policy_mode: None,
            task_ledger_required: false,
        },
    )
    .await;

    let mut saw_routing_decision = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let envelope = events.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(turn.turn_id.as_str()) {
                continue;
            }
            match envelope.event {
                roder_api::events::RoderEvent::InferenceRoutingDecision(event) => {
                    saw_routing_decision = true;
                    assert_eq!(event.default_selection.provider, PROVIDER_MOCK);
                    assert_eq!(event.default_selection.model, "mock");
                }
                roder_api::events::RoderEvent::TurnCompleted(_) => break,
                roder_api::events::RoderEvent::TurnFailed(event) => {
                    panic!("turn failed: {}", event.error)
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert!(saw_routing_decision);
    let contexts = contexts.lock().unwrap();
    assert_eq!(contexts.len(), 1);
    assert!(
        contexts[0]
            .signals
            .iter()
            .any(|signal| signal.key == "profile" && signal.value == "coding")
    );
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn model_switch_providers_select_updates_protocol_thread_model_for_next_turn() {
    let engine = Arc::new(TaskCallingEngine {
        hang_child: false,
        parent_calls: Mutex::new(0),
        requests: Mutex::new(Vec::new()),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    let started: ThreadStartResult = request(
        &client,
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": workspace.workspace_id,
            "rootId": workspace.root_id,
            "ephemeral": false
        })),
    )
    .await;
    let thread_id = started.thread.id.clone();

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_MOCK.to_string(),
            model: Some("alternate-mock-model".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: Some(thread_id.clone()),
        },
    )
    .await;
    assert_eq!(selected.model, "alternate-mock-model");
    assert_eq!(
        selected.model_profile.as_deref(),
        Some("alternate-mock-model")
    );
    assert!(
        selected
            .model_switch_summary
            .as_deref()
            .is_some_and(|summary| {
                summary.contains("previous profile roder/mock/mock")
                    && summary.contains("Current profile roder/mock/alternate-mock-model")
            })
    );

    let _: TurnStartResult = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": thread_id,
            "input": [{ "type": "text", "text": "hello" }]
        })),
    )
    .await;

    let request = wait_for_recorded_request(&engine).await;
    assert_eq!(request.model.provider, PROVIDER_MOCK);
    assert_eq!(request.model.model, "alternate-mock-model");
}

#[tokio::test]
async fn model_switch_with_thread_id_does_not_change_global_default_model() {
    let engine = Arc::new(TaskCallingEngine {
        hang_child: false,
        parent_calls: Mutex::new(0),
        requests: Mutex::new(Vec::new()),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    let started: ThreadStartResult = request(
        &client,
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": workspace.workspace_id,
            "rootId": workspace.root_id,
            "ephemeral": false
        })),
    )
    .await;

    let _: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_MOCK.to_string(),
            model: Some("alternate-mock-model".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: Some(started.thread.id.clone()),
        },
    )
    .await;

    let initialized: InitializeResult = request(&client, "initialize", None).await;
    assert_eq!(initialized.provider, PROVIDER_MOCK);
    assert_eq!(initialized.model, "mock");

    let next_thread = start_thread(&client).await;
    assert_eq!(next_thread.model_provider, PROVIDER_MOCK);
    assert_eq!(next_thread.model, "mock");
}

#[tokio::test]
async fn model_switch_with_thread_id_preserves_effective_reasoning_for_turn() {
    struct ProviderAliasEngine {
        id: &'static str,
        inner: Arc<TaskCallingEngine>,
    }

    #[async_trait::async_trait]
    impl InferenceEngine for ProviderAliasEngine {
        fn id(&self) -> InferenceEngineId {
            self.id.to_string()
        }

        fn capabilities(&self) -> InferenceCapabilities {
            self.inner.capabilities()
        }

        async fn list_models(
            &self,
            ctx: InferenceProviderContext<'_>,
        ) -> anyhow::Result<Vec<ModelDescriptor>> {
            self.inner.list_models(ctx).await
        }

        async fn stream_turn(
            &self,
            ctx: InferenceTurnContext<'_>,
            request: AgentInferenceRequest,
        ) -> anyhow::Result<InferenceEventStream> {
            self.inner.stream_turn(ctx, request).await
        }
    }

    let engine = Arc::new(TaskCallingEngine::new(false));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    builder.inference_engine(Arc::new(ProviderAliasEngine {
        id: PROVIDER_CODEX,
        inner: engine.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let started = start_thread(&client).await;

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_CODEX.to_string(),
            model: Some("gpt-5.5".to_string()),
            reasoning: None,
            thread_id: Some(started.thread.id.clone()),
        },
    )
    .await;
    assert_eq!(selected.reasoning, REASONING_MEDIUM);

    let _: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_CODEX.to_string(),
            model: Some("gpt-5.5".to_string()),
            reasoning: Some(REASONING_HIGH.to_string()),
            thread_id: None,
        },
    )
    .await;

    let _: TurnStartResult = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "input": [{ "type": "text", "text": "hello" }]
        })),
    )
    .await;

    let request = wait_for_recorded_request(&engine).await;
    assert_eq!(request.model.provider, PROVIDER_CODEX);
    assert_eq!(request.model.model, "gpt-5.5");
    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_MEDIUM));
}

#[tokio::test]
async fn native_selection_accepts_canonical_model_ref_and_rejects_other_backends() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let settings: SettingsGetResult = request(&client, "settings/get", None).await;
    assert_eq!(settings.default_backend, roder_api::BACKEND_RODER);

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: Some(roder_api::BACKEND_RODER.to_string()),
            provider: PROVIDER_MOCK.to_string(),
            model: Some("roder/mock/alternate-mock-model".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.backend, roder_api::BACKEND_RODER);
    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "alternate-mock-model");

    let selected: ModelSelectResult = rpc_expect_ok(
        &client,
        "model/select",
        ModelSelectParams {
            selection: ModelSelectChoice::Manual {
                backend: Some(roder_api::BACKEND_RODER.to_string()),
                provider: "roder/mock/gpt-5.5".to_string(),
                model: None,
                reasoning: Some(REASONING_MEDIUM.to_string()),
            },
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.backend, roder_api::BACKEND_RODER);
    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "gpt-5.5");

    let wrong_backend = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("providers/select-wrong-backend")),
            method: "providers/select".to_string(),
            params: Some(
                serde_json::to_value(ProviderSelectParams {
                    backend: Some(roder_api::BACKEND_CODEX.to_string()),
                    provider: PROVIDER_MOCK.to_string(),
                    model: Some("mock".to_string()),
                    reasoning: None,
                    thread_id: None,
                })
                .unwrap(),
            ),
        })
        .await;
    assert!(wrong_backend.result.is_none());
    let error = wrong_backend.error.expect("wrong backend should fail");
    assert_eq!(error.code, -32602);
    assert!(error.message.contains("only supports backend"));
}
