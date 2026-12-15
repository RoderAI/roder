use super::*;

#[tokio::test]
async fn model_profile_routes_request_knobs_to_next_inference() {
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.5".to_string(),
        model_profiles: std::collections::HashMap::from([(
            ModelRef::roder(roder_api::catalog::PROVIDER_OPENAI, "gpt-5.5"),
            test_model_profile("gpt-5.5"),
        )]),
        ..RuntimeConfig::default()
    })
    .await;

    let tool_names = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert!(tool_names.contains(&"apply_patch"));
    assert!(tool_names.contains(&"edit"));
    assert!(tool_names.contains(&"multi_edit"));
    assert!(tool_names.contains(&"write_file"));
    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_LOW));
    assert_eq!(request.runtime.parallel_tool_calls, Some(false));
    assert_eq!(request.runtime.auto_compact_token_limit, Some(123_000));
    assert!(
        request
            .instructions
            .developer
            .as_deref()
            .unwrap_or_default()
            .contains("Use the provided context as the current working set")
    );
    assert_eq!(
        request
            .metadata
            .pointer("/modelProfile/modelRef")
            .and_then(serde_json::Value::as_str),
        Some("roder/openai/gpt-5.5")
    );
    assert_eq!(
        request
            .metadata
            .pointer("/modelProfile/schemaPolicy")
            .and_then(serde_json::Value::as_str),
        Some("standard_required_first")
    );
}

#[tokio::test]
async fn persistent_codex_budget_respects_shorter_limits_without_enabling_ultra() {
    for (limit, expected) in [(None, 86400), (Some(600), 600)] {
        let request = captured_profile_request(RuntimeConfig {
            default_provider: roder_api::PROVIDER_CODEX.into(),
            default_model: "gpt-6.3-astra".into(),
            reasoning: Some(roder_api::REASONING_PERSISTENT.into()),
            turn_deadline_seconds: limit,
            ..RuntimeConfig::default()
        })
        .await;
        assert_eq!(request.reasoning.level.as_deref(), Some("persistent"));
        let remaining = request.runtime.deadline_remaining_seconds.unwrap();
        assert!((expected - 5..=expected).contains(&remaining));
        let context = request.instructions.developer_context.unwrap();
        assert!(
            context.contains("<persistent_mode>") && context.contains("<current_time_reminder>")
        );
        assert!(
            !request
                .instructions
                .developer
                .unwrap()
                .contains("Proactive multi-agent delegation is active")
        );
    }
}

#[tokio::test]
async fn ultra_reasoning_reaches_transport_state_and_enables_proactive_delegation() {
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.6-sol".to_string(),
        reasoning: Some(REASONING_ULTRA.to_string()),
        ..RuntimeConfig::default()
    })
    .await;

    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_ULTRA));
    let developer = request
        .instructions
        .developer
        .as_deref()
        .expect("ultra developer instructions");
    assert!(developer.contains("Proactive multi-agent delegation is active"));
}

#[tokio::test]
async fn lower_sol_effort_requires_explicit_multi_agent_request() {
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.6-sol".to_string(),
        reasoning: Some(roder_api::catalog::REASONING_MEDIUM.to_string()),
        ..RuntimeConfig::default()
    })
    .await;

    let developer = request
        .instructions
        .developer
        .as_deref()
        .expect("sol developer instructions");
    assert!(developer.contains("Do not spawn sub-agents unless"));
    assert!(!developer.contains("Proactive multi-agent delegation is active"));
}

#[tokio::test]
async fn luna_does_not_receive_codex_v2_multi_agent_policy() {
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.6-luna".to_string(),
        reasoning: Some(roder_api::catalog::REASONING_MAX.to_string()),
        ..RuntimeConfig::default()
    })
    .await;

    let developer = request
        .instructions
        .developer
        .as_deref()
        .unwrap_or_default();
    assert!(!developer.contains("Do not spawn sub-agents unless"));
    assert!(!developer.contains("Proactive multi-agent delegation is active"));
}

#[tokio::test]
async fn swarm_mode_selects_proactive_coordination_without_ultra_effort() {
    for model in ["gpt-5.6-sol", "gpt-5.6-luna"] {
        let request = captured_profile_request(RuntimeConfig {
            default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
            default_model: model.into(),
            reasoning: Some(roder_api::catalog::REASONING_MEDIUM.into()),
            agent_swarm_mode: true,
            ..Default::default()
        })
        .await;
        let developer = request.instructions.developer.unwrap();
        assert!(developer.contains(roder_api::subagents::AGENT_SWARM_MODE_REMINDER));
        assert!(developer.contains("Proactive multi-agent delegation is active"));
        assert!(!developer.contains("Do not spawn sub-agents unless"));
    }
}

#[tokio::test]
async fn ultra_mode_enables_proactive_multi_agent_for_any_model() {
    // Luna has no Ultra effort, but ultra mode still injects proactive policy.
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.6-luna".to_string(),
        reasoning: Some(roder_api::catalog::REASONING_MAX.to_string()),
        ultra_mode: true,
        ..RuntimeConfig::default()
    })
    .await;

    let developer = request
        .instructions
        .developer
        .as_deref()
        .expect("ultra mode developer instructions");
    assert!(developer.contains("Proactive multi-agent delegation is active"));
    assert!(developer.contains("spawn_agent"));
}

#[tokio::test]
async fn ultra_mode_overrides_explicit_request_only_on_sol() {
    // Medium Sol effort is normally explicit-request-only; ultra mode flips
    // it to proactive without requiring Ultra reasoning effort.
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.6-sol".to_string(),
        reasoning: Some(roder_api::catalog::REASONING_MEDIUM.to_string()),
        ultra_mode: true,
        ..RuntimeConfig::default()
    })
    .await;

    let developer = request
        .instructions
        .developer
        .as_deref()
        .expect("ultra mode sol developer instructions");
    assert!(developer.contains("Proactive multi-agent delegation is active"));
    assert!(!developer.contains("Do not spawn sub-agents unless"));
}

#[tokio::test]
async fn turn_developer_context_reaches_inference_and_does_not_persist() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );

    async fn run_turn(runtime: &Arc<Runtime>, developer_context: Option<String>) {
        let mut rx = runtime.subscribe_events();
        let turn_id = runtime
            .start_turn(StartTurnRequest {
                thread_id: "thread-turn-context".to_string(),
                message: "hello".to_string(),
                images: Vec::new(),
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                workspace: test_workspace(),
                instructions: InstructionBundle::default(),
                developer_context,
                task_ledger_required: false,
                service_tier_override: None,
            })
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let envelope = rx.recv().await.unwrap();
                if envelope.turn_id.as_deref() != Some(&turn_id) {
                    continue;
                }
                match envelope.event {
                    RoderEvent::TurnCompleted(_) => break,
                    RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                    _ => {}
                }
            }
        })
        .await
        .unwrap();
    }

    run_turn(
        &runtime,
        Some("Connected accounts: example-service.".to_string()),
    )
    .await;
    let request = captured.lock().unwrap().clone().unwrap();
    assert_eq!(
        request.instructions.developer_context.as_deref(),
        Some("Connected accounts: example-service.")
    );

    // The context is per-turn only: the next turn on the same thread
    // without a developerContext must not see the previous one.
    run_turn(&runtime, None).await;
    let request = captured.lock().unwrap().clone().unwrap();
    assert_eq!(request.instructions.developer_context, None);
}

#[tokio::test]
async fn tool_search_overrides_route_to_next_inference_request() {
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
        default_model: "gpt-5.4".to_string(),
        tool_search: ToolSearchConfig {
            mode: roder_api::inference::ToolSearchMode::Auto,
            max_catalog_items: Some(100),
            ..ToolSearchConfig::default()
        },
        provider_tool_search: std::collections::HashMap::from([(
            roder_api::catalog::PROVIDER_MOCK.to_string(),
            roder_api::inference::ToolSearchConfigOverlay {
                include_skills: Some(false),
                provider_variant: Some(roder_api::inference::ToolSearchProviderVariant::Regex),
                ..Default::default()
            },
        )]),
        model_tool_search: std::collections::HashMap::from([(
            ModelRef::roder(roder_api::catalog::PROVIDER_MOCK, "gpt-5.4"),
            roder_api::inference::ToolSearchConfigOverlay {
                mode: Some(roder_api::inference::ToolSearchMode::ProviderNative),
                max_catalog_items: Some(25),
                provider_variant: Some(roder_api::inference::ToolSearchProviderVariant::Bm25),
                ..Default::default()
            },
        )]),
        ..RuntimeConfig::default()
    })
    .await;

    assert_eq!(
        request.runtime.tool_search.mode,
        roder_api::inference::ToolSearchMode::ProviderNative
    );
    assert_eq!(request.runtime.tool_search.max_catalog_items, Some(25));
    assert_eq!(
        request.runtime.tool_search.provider_variant,
        roder_api::inference::ToolSearchProviderVariant::Bm25
    );
}

#[tokio::test]
async fn context_entrypoint_hints_use_turn_workspace() {
    let process_workspace = runtime_test_workspace("entrypoint-process");
    let thread_workspace = runtime_test_workspace("entrypoint-thread");
    std::fs::create_dir_all(process_workspace.join("src")).unwrap();
    std::fs::create_dir_all(thread_workspace.join("src")).unwrap();
    std::fs::write(
        process_workspace.join("src/sidebar-thread-groups.ts"),
        "export const desktopLeak = true;\n",
    )
    .unwrap();
    std::fs::write(
        thread_workspace.join("src/voice-plan-feedback.ts"),
        "export const voicePlanFeedback = true;\n",
    )
    .unwrap();

    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    builder.context_planner(Arc::new(roder_context::EntrypointContextPlanner::new(
        process_workspace.clone(),
    )));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(process_workspace.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();

    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-workspace-entrypoint".to_string(),
            message: "investigate voice plan feedback".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: thread_workspace.display().to_string(),
            instructions: crate::instructions::default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    let request = captured.lock().unwrap().clone().expect("captured request");
    let transcript_text = request
        .transcript
        .iter()
        .map(|item| match item {
            TranscriptItem::UserMessage(message) => message.text.as_str(),
            _ => "",
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(transcript_text.contains("src/voice-plan-feedback.ts"));
    assert!(!transcript_text.contains("src/sidebar-thread-groups.ts"));

    let _ = std::fs::remove_dir_all(process_workspace);
    let _ = std::fs::remove_dir_all(thread_workspace);
}

#[tokio::test]
async fn model_profile_user_model_knobs_override_profile_defaults() {
    let key = ModelRef::roder(roder_api::catalog::PROVIDER_OPENAI, "gpt-5.5");
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.5".to_string(),
        reasoning: Some(REASONING_HIGH.to_string()),
        auto_compact_token_limit: Some(999),
        model_edit_tools: std::collections::HashMap::from([(
            key.clone(),
            EDIT_TOOL_PATCH.to_string(),
        )]),
        model_parallel_tool_calls: std::collections::HashMap::from([(key.clone(), true)]),
        model_profiles: std::collections::HashMap::from([(key, test_model_profile("gpt-5.5"))]),
        ..RuntimeConfig::default()
    })
    .await;

    let tool_names = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert!(tool_names.contains(&"apply_patch"));
    assert!(!tool_names.contains(&"edit"));
    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_HIGH));
    assert_eq!(request.runtime.parallel_tool_calls, Some(true));
    assert_eq!(request.runtime.auto_compact_token_limit, Some(999));
}

#[tokio::test]
async fn runtime_tool_allowlist_filters_advertised_tools() {
    let key = ModelRef::roder(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5");
    let request = captured_profile_request(RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
        default_model: "gpt-5.5".to_string(),
        tool_allowlist: vec!["edit".to_string()],
        model_profiles: std::collections::HashMap::from([(
            key,
            test_model_profile_for_provider(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
        )]),
        ..RuntimeConfig::default()
    })
    .await;

    let tool_names = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(tool_names, vec!["edit"]);
}
