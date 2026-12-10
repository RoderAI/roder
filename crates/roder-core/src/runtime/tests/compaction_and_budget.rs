use super::*;

#[test]
fn interactive_explicit_turn_deadline_has_bounded_remaining_time() {
    let config = RuntimeConfig {
        runtime_profile: RuntimeProfile::Interactive,
        turn_deadline_seconds: Some(60),
        ..RuntimeConfig::default()
    };

    let deadline = turn_deadline_for_config(&config).expect("configured turn deadline");
    let remaining = deadline_remaining_seconds(Some(deadline));

    assert!(
        matches!(remaining, Some(1..=60)),
        "interactive deadline must be positive and no longer than configured: {remaining:?}"
    );
}

#[test]
fn interactive_without_turn_deadline_stays_unbounded() {
    let config = RuntimeConfig {
        runtime_profile: RuntimeProfile::Interactive,
        turn_deadline_seconds: None,
        ..RuntimeConfig::default()
    };

    assert_eq!(turn_deadline_for_config(&config), None);
}

#[test]
fn synthetic_app_server_events_are_not_thread_events() {
    for thread_id in ["app-server", "runtime", "thread-workflow"] {
        assert!(!should_persist_thread_event(thread_id));
    }
    assert!(should_persist_thread_event("thread-discovery"));
    assert!(should_persist_thread_event("thread-plan"));
    assert!(should_persist_thread_event("thread-process"));
    assert!(should_persist_thread_event("thread-1"));
}

#[test]
fn server_side_compaction_uses_catalog_ninety_percent_default() {
    assert_eq!(
        server_side_compaction_threshold(&RuntimeConfig::default(), "openai", "gpt-5.5"),
        Some(244_800)
    );
    assert_eq!(
        server_side_compaction_threshold(&RuntimeConfig::default(), "codex", "gpt-5.3-codex-spark"),
        Some(115_200)
    );
}

#[test]
fn server_side_compaction_respects_explicit_config_override() {
    let cfg = RuntimeConfig {
        auto_compact_token_limit: Some(123_456),
        ..RuntimeConfig::default()
    };

    assert_eq!(
        server_side_compaction_threshold(&cfg, "openai", "gpt-5.5"),
        Some(123_456)
    );
}

#[test]
fn custom_chat_budget_reserves_output_and_tool_schema() {
    assert_eq!(custom_chat_prompt_limit(16_384), 12_288);
    assert_eq!(custom_chat_prompt_limit_for_output(16_384, 6_000), 9_872);
    let request = AgentInferenceRequest {
        model: ModelSelection::roder("custom-chat", "unknown-model"),
        instructions: InstructionBundle {
            system: Some("system".repeat(100)),
            ..Default::default()
        },
        transcript: Vec::new(),
        tools: vec![ToolSpec {
            name: "read_file".into(),
            description: "description".repeat(100),
            parameters: serde_json::json!({"type":"object"}),
        }],
        tool_choice: ToolChoice::Auto,
        reasoning: Default::default(),
        output: Default::default(),
        runtime: Default::default(),
        metadata: serde_json::json!({}),
    };
    assert!(custom_chat_request_overhead(&request) > 500);
}

#[tokio::test]
async fn oversized_custom_chat_summary_falls_back_without_losing_first_goal() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            custom_chat_providers: HashMap::from([(
                PROVIDER_MOCK.into(),
                CustomChatProviderBudget {
                    context_window: Some(16_384),
                    tool_allowlist: Vec::new(),
                },
            )]),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let mut head = vec![TranscriptItem::UserMessage(UserMessage::text(
        "Keep original task goal",
    ))];
    head.extend(
        (0..30).map(|_| TranscriptItem::UserMessage(UserMessage::text("old output ".repeat(200)))),
    );
    let (summary, strategy) = runtime
        .build_compaction_summary(
            crate::compaction_summary::CompactionSummaryContext {
                thread_id: &"test-thread".into(),
                turn_id: &"test-turn".into(),
                provider: PROVIDER_MOCK,
                model: "unknown-custom-model",
                cache_expiry: None,
            },
            &head,
            &head,
            None,
            false,
        )
        .await
        .unwrap();
    assert_eq!(strategy, "deterministic");
    assert!(summary.contains("Keep original task goal"));
    assert!(captured.lock().unwrap().is_none());
}

#[tokio::test]
async fn unknown_custom_chat_model_compacts_before_request() {
    assert_custom_chat_model_compacts_before_request("unknown-custom-model").await;
}

#[tokio::test]
async fn custom_chat_catalog_model_collision_uses_configured_window() {
    assert_custom_chat_model_compacts_before_request("gpt-5.5").await;
}

async fn assert_custom_chat_model_compacts_before_request(model: &str) {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-custom-chat-compaction-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.into(),
                default_model: model.into(),
                custom_chat_providers: HashMap::from([(
                    PROVIDER_MOCK.into(),
                    CustomChatProviderBudget {
                        context_window: Some(16_384),
                        tool_allowlist: Vec::new(),
                    },
                )]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    runtime
        .persist_turn_item(
            &thread_id,
            &"old-turn".into(),
            &TranscriptItem::UserMessage(UserMessage::text("old work ".repeat(7_000))),
        )
        .await
        .unwrap();
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "continue".into(),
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
    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(10), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_id)
            && matches!(envelope.event, RoderEvent::TurnCompleted(_))
        {
            break;
        }
        if let RoderEvent::TurnFailed(event) = envelope.event {
            panic!("custom chat turn failed: {}", event.error);
        }
    }
    let request = captured.lock().unwrap().clone().unwrap();
    assert_eq!(request.output.max_tokens, Some(2_048));
    assert!(matches!(
        request.transcript.first(),
        Some(TranscriptItem::ContextCompaction(_))
    ));
    assert!(request.transcript.iter().any(
        |item| matches!(item, TranscriptItem::UserMessage(message) if message.text == "continue")
    ));
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn oversized_initial_custom_chat_input_fails_without_sampling() {
    assert_custom_chat_input_fails_without_sampling(16_384).await;
}

#[tokio::test]
async fn zero_custom_chat_context_window_fails_without_sampling() {
    assert_custom_chat_input_fails_without_sampling(0).await;
}

async fn assert_custom_chat_input_fails_without_sampling(context_window: u32) {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.into(),
                default_model: "unknown-custom-model".into(),
                custom_chat_providers: HashMap::from([(
                    PROVIDER_MOCK.into(),
                    CustomChatProviderBudget {
                        context_window: Some(context_window),
                        tool_allowlist: Vec::new(),
                    },
                )]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "input ".repeat(12_000),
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
    let mut error = None;
    for _ in 0..30 {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_id)
            && let RoderEvent::TurnFailed(failure) = envelope.event
        {
            error = Some(failure.error);
            break;
        }
    }
    assert!(error.unwrap().contains("no history was dropped"));
    assert!(captured.lock().unwrap().is_none());
}

#[tokio::test]
async fn pre_request_compaction_runs_when_server_side_model_is_at_context_window() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingProviderEngine {
        provider_id: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        request: captured.clone(),
    }));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-pre-request-compaction-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
                default_model: "gpt-5.5".to_string(),
                file_backed_dynamic_context: true,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread(Some("Pre-request compaction".to_string()))
        .await
        .unwrap()
        .thread_id;
    let old_turn = "old-turn".to_string();
    runtime
        .persist_turn_item(
            &thread_id,
            &old_turn,
            &TranscriptItem::UserMessage(UserMessage::text("old context ".repeat(4_300_000))),
        )
        .await
        .unwrap();

    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "continue".to_string(),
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
    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_id)
            && matches!(envelope.event, RoderEvent::TurnCompleted(_))
        {
            break;
        }
    }

    let request = captured.lock().unwrap().clone().unwrap();
    assert!(
        matches!(
            request.transcript.first(),
            Some(TranscriptItem::ContextCompaction(_))
        ),
        "provider request should start with a local emergency compaction item"
    );
    assert!(
        request.transcript.len() < 4,
        "provider request should not replay the full oversized prior transcript: {:?}",
        request.transcript
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn continue_after_context_window_failure_compacts_before_provider_request() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-context-failure-continue-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                file_backed_dynamic_context: true,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread(Some("Context failure continue".to_string()))
        .await
        .unwrap()
        .thread_id;
    let failed_turn = "failed-turn".to_string();
    runtime
        .persist_turn_item(
            &thread_id,
            &failed_turn,
            &TranscriptItem::UserMessage(UserMessage::text("old work ".repeat(10_000))),
        )
        .await
        .unwrap();
    runtime
        .persist_turn_item(
            &thread_id,
            &failed_turn,
            &TranscriptItem::Error(ErrorRecord {
                message: "Your input exceeds the context window of this model. Please adjust your input and try again."
                    .to_string(),
            }),
        )
        .await
        .unwrap();

    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "continue".to_string(),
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
    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_id)
            && matches!(envelope.event, RoderEvent::TurnCompleted(_))
        {
            break;
        }
    }

    let request = captured.lock().unwrap().clone().unwrap();
    assert!(
        matches!(
            request.transcript.first(),
            Some(TranscriptItem::ContextCompaction(_))
        ),
        "provider request after context-window failure should start with local compaction"
    );
    assert!(
        request
            .transcript
            .iter()
            .any(|item| matches!(item, TranscriptItem::UserMessage(message) if message.text == "continue")),
        "current continue prompt must be preserved: {:?}",
        request.transcript
    );
    assert!(
        !request.transcript.iter().any(
            |item| matches!(item, TranscriptItem::Error(error) if error.message.contains("context window"))
        ),
        "raw prior context-window error should be summarized, not replayed: {:?}",
        request.transcript
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn workspace_for_thread_falls_back_when_metadata_is_missing() {
    let workspace = test_workspace();
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(MetadataMissingStoreFactory));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            workspace: Some(workspace.clone()),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();

    let resolved = runtime
        .workspace_for_thread(&ThreadId::from("thread-workflow"))
        .await
        .unwrap();

    assert_eq!(resolved, workspace);
}
