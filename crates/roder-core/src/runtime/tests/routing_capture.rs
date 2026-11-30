use super::*;

#[tokio::test]
async fn inference_router_selection_changes_request_model_and_records_event() {
    let default_requests = Arc::new(StdMutex::new(Vec::<AgentInferenceRequest>::new()));
    let routed_requests = Arc::new(StdMutex::new(Vec::<AgentInferenceRequest>::new()));
    let contexts = Arc::new(StdMutex::new(Vec::<InferenceRoutingContext>::new()));
    let selected = ModelSelection::roder("routed-provider", "routed-model");
    let default = ModelSelection::roder(roder_api::catalog::PROVIDER_MOCK, "mock");
    let decision = InferenceRoutingDecision {
        reasoning: Some(ReasoningConfig {
            enabled: true,
            level: Some(REASONING_LOW.to_string()),
        }),
        confidence: Some(0.91),
        baseline: Some(default.clone()),
        matched_signals: vec![roder_api::inference_routing::InferenceRoutingSignal::new(
            "intent", "routine",
        )],
        ..InferenceRoutingDecision::selected("test-router", selected.clone(), "routine request")
    };

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(RoutingCaptureEngine {
        id: roder_api::catalog::PROVIDER_MOCK,
        models: vec![routing_test_model("mock", &[REASONING_LOW])],
        requests: default_requests.clone(),
    }));
    builder.inference_engine(Arc::new(RoutingCaptureEngine {
        id: "routed-provider",
        models: vec![routing_test_model(
            "routed-model",
            &[REASONING_LOW, REASONING_MEDIUM],
        )],
        requests: routed_requests.clone(),
    }));
    builder.inference_router(Arc::new(StaticRouter {
        id: "test-router",
        decision,
        contexts: contexts.clone(),
    }));
    let thread_root =
        std::env::temp_dir().join(format!("roder-routing-auto-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: default.provider.clone(),
                default_model: default.model.clone(),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Routing auto".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: Some(default.provider.clone()),
            model: Some(default.model.clone()),
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            selection_mode: Some(ModelSelectionMode::auto(
                "test-router:coding",
                "test-router",
                "Auto: Coding",
                default.clone(),
                Some("coding".to_string()),
                None,
            )),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "small cleanup".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let mut routing_event = None;
    let mut inference_started = None;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::InferenceRoutingDecision(event) => {
                    routing_event = Some(event);
                }
                RoderEvent::InferenceStarted(event) => {
                    inference_started = Some(event);
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert!(default_requests.lock().unwrap().is_empty());
    let routed_requests = routed_requests.lock().unwrap();
    assert_eq!(routed_requests.len(), 1);
    assert_eq!(routed_requests[0].model, selected);
    assert_eq!(
        routed_requests[0].reasoning.level.as_deref(),
        Some(REASONING_LOW)
    );
    assert_eq!(
        routed_requests[0].metadata["inferenceRouting"]["outcome"],
        "selected"
    );

    let routing_event = routing_event.expect("routing decision event");
    assert_eq!(routing_event.default_selection, default);
    assert_eq!(routing_event.selected_selection, selected);
    assert_eq!(
        routing_event.decision.outcome,
        InferenceRoutingOutcome::Selected
    );
    assert_eq!(
        inference_started.expect("inference started event").model,
        selected
    );

    let contexts = contexts.lock().unwrap();
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0].default_selection, default);
    assert_eq!(contexts[0].candidates.len(), 2);
    assert!(
        contexts[0]
            .signals
            .iter()
            .any(|signal| signal.key == "profile" && signal.value == "coding")
    );
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn inference_router_is_bypassed_for_explicit_selection() {
    let requests = Arc::new(StdMutex::new(Vec::<AgentInferenceRequest>::new()));
    let contexts = Arc::new(StdMutex::new(Vec::<InferenceRoutingContext>::new()));
    let selected = ModelSelection::roder(roder_api::catalog::PROVIDER_MOCK, "mock");

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(RoutingCaptureEngine {
        id: roder_api::catalog::PROVIDER_MOCK,
        models: vec![routing_test_model("mock", &[REASONING_LOW])],
        requests: requests.clone(),
    }));
    builder.inference_router(Arc::new(StaticRouter {
        id: "test-router",
        decision: InferenceRoutingDecision::selected(
            "test-router",
            ModelSelection::roder("missing", "missing"),
            "would route if called",
        ),
        contexts: contexts.clone(),
    }));
    let thread_root =
        std::env::temp_dir().join(format!("roder-routing-explicit-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: selected.provider.clone(),
                default_model: selected.model.clone(),
                inference_router: RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some("test-router".to_string()),
                },
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Routing explicit".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: Some(selected.provider.clone()),
            model: Some(selected.model.clone()),
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            selection_mode: Some(ModelSelectionMode::auto(
                "test-router:default",
                "test-router",
                "Auto",
                selected.clone(),
                None,
                None,
            )),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id,
            message: "use explicit selection".to_string(),
            images: Vec::new(),
            provider_override: Some(selected.provider.clone()),
            model_override: Some(selected.model.clone()),
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let mut saw_routing_event = false;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::InferenceRoutingDecision(_) => {
                    saw_routing_event = true;
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert!(!saw_routing_event);
    assert!(contexts.lock().unwrap().is_empty());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, selected);
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn inference_router_is_bypassed_for_manual_selection_mode() {
    let requests = Arc::new(StdMutex::new(Vec::<AgentInferenceRequest>::new()));
    let contexts = Arc::new(StdMutex::new(Vec::<InferenceRoutingContext>::new()));
    let selected = ModelSelection::roder(roder_api::catalog::PROVIDER_MOCK, "mock");

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(RoutingCaptureEngine {
        id: roder_api::catalog::PROVIDER_MOCK,
        models: vec![routing_test_model("mock", &[REASONING_LOW])],
        requests: requests.clone(),
    }));
    builder.inference_router(Arc::new(StaticRouter {
        id: "test-router",
        decision: InferenceRoutingDecision::selected(
            "test-router",
            ModelSelection::roder("missing", "missing"),
            "would route if called",
        ),
        contexts: contexts.clone(),
    }));
    let thread_root =
        std::env::temp_dir().join(format!("roder-routing-manual-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: selected.provider.clone(),
                default_model: selected.model.clone(),
                inference_router: RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some("test-router".to_string()),
                },
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Routing manual".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: Some(selected.provider.clone()),
            model: Some(selected.model.clone()),
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            selection_mode: Some(ModelSelectionMode::manual(
                selected.provider.clone(),
                selected.model.clone(),
                None,
            )),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id,
            message: "use selected manual model".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let mut saw_routing_event = false;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::InferenceRoutingDecision(_) => {
                    saw_routing_event = true;
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert!(!saw_routing_event);
    assert!(contexts.lock().unwrap().is_empty());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, selected);
    let _ = std::fs::remove_dir_all(thread_root);
}

#[test]
fn enabled_inference_router_requires_registered_router() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));

    let err = match Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            inference_router: RuntimeInferenceRouterConfig {
                enabled: true,
                router_id: Some("missing-router".to_string()),
            },
            ..RuntimeConfig::default()
        },
    ) {
        Ok(_) => panic!("runtime should reject unknown inference router"),
        Err(err) => err,
    };

    assert!(
        err.to_string()
            .contains("inference router \"missing-router\" is not registered")
    );
}
