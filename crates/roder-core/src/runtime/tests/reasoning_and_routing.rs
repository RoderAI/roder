use super::*;

#[tokio::test]
async fn automations_can_create_project_thread_with_model_overrides() {
    let runtime = Runtime::fake().unwrap();
    let workspace = std::env::temp_dir().join("project");
    let metadata = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Automation: nightly status".to_string()),
            workspace: workspace.display().to_string(),
            workspace_id: None,
            root_id: None,
            provider: Some("mock".to_string()),
            model: Some("mock".to_string()),
            selection_mode: None,
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap();

    assert_eq!(
        metadata.title.as_deref(),
        Some("Automation: nightly status")
    );
    assert_eq!(metadata.workspace, workspace.display().to_string());
    assert_eq!(metadata.provider.as_deref(), Some("mock"));
    assert_eq!(metadata.model.as_deref(), Some("mock"));
}

#[tokio::test]
async fn prior_provider_compaction_boundary_is_used_on_next_turn() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingProviderEngine {
        provider_id: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        request: captured.clone(),
    }));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-provider-compaction-boundary-{}",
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
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread(Some("Provider compaction boundary".to_string()))
        .await
        .unwrap()
        .thread_id;
    let old_turn = "old-turn".to_string();
    runtime
        .persist_turn_item(
            &thread_id,
            &old_turn,
            &TranscriptItem::UserMessage(UserMessage::text(
                "old history that must not be replayed after provider compaction",
            )),
        )
        .await
        .unwrap();
    runtime
        .persist_turn_item(
            &thread_id,
            &old_turn,
            &TranscriptItem::AssistantMessage(AssistantMessage {
                text: "old answer".to_string(),
                phase: None,
            }),
        )
        .await
        .unwrap();
    runtime
        .persist_turn_item(
            &thread_id,
            &old_turn,
            &TranscriptItem::ProviderMetadata(serde_json::json!({
                "output": [{
                    "id": "cmp_1",
                    "type": "compaction",
                    "encrypted_content": "opaque-state"
                }]
            })),
        )
        .await
        .unwrap();
    runtime
        .persist_turn_item(
            &thread_id,
            &old_turn,
            &TranscriptItem::AssistantMessage(AssistantMessage {
                text: "after compact".to_string(),
                phase: None,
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
    let compaction_idx = request.transcript.iter().position(|item| {
        matches!(
            item,
            TranscriptItem::ProviderMetadata(metadata)
                if crate::compaction::provider_metadata_has_compaction(metadata)
        )
    });
    assert!(
        compaction_idx.is_some(),
        "next provider request should include the provider compaction item: {:?}",
        request.transcript
    );
    // Skill/context injectors may prepend non-history items, but no prior-turn
    // conversation may appear before the latest provider compaction boundary.
    let history_before_boundary =
        request
            .transcript
            .iter()
            .take(compaction_idx.unwrap())
            .any(|item| match item {
                TranscriptItem::AssistantMessage(_)
                | TranscriptItem::ToolCall(_)
                | TranscriptItem::ToolResult(_) => true,
                TranscriptItem::UserMessage(message) => {
                    !message.text.contains("<skills>") && message.text != "continue"
                }
                _ => false,
            });
    assert!(
        !history_before_boundary,
        "pre-provider-compaction conversation must not be replayed: {:?}",
        request.transcript
    );
    assert!(
        !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::UserMessage(message)
                    if message.text.contains("old history that must not be replayed")
            )
        }),
        "pre-provider-compaction history must not be replayed: {:?}",
        request.transcript
    );
    assert!(
        request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::UserMessage(message) if message.text == "continue"
            )
        }),
        "current continue prompt must be preserved: {:?}",
        request.transcript
    );
    assert_eq!(
        request.runtime.auto_compact_token_limit,
        Some(244_800),
        "gpt-5.5 should keep server-side auto compaction configured"
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[test]
fn server_side_compaction_is_only_enabled_for_supported_models() {
    let cfg = RuntimeConfig {
        auto_compact_token_limit: Some(123_456),
        ..RuntimeConfig::default()
    };

    assert_eq!(server_side_compaction_threshold(&cfg, "mock", "mock"), None);
    assert_eq!(
        server_side_compaction_threshold(&cfg, "codex", "codex-auto-review"),
        None
    );
}

#[test]
fn reasoning_is_disabled_for_models_without_reasoning_support() {
    let cfg = RuntimeConfig {
        reasoning: Some(REASONING_HIGH.to_string()),
        ..RuntimeConfig::default()
    };

    assert_eq!(
        effective_reasoning_for_model(&cfg, "anthropic", "claude-haiku-4-5-20251001"),
        REASONING_NONE
    );
    assert_eq!(
        reasoning_for_model(&cfg, "anthropic", "claude-haiku-4-5-20251001"),
        ReasoningConfig::default()
    );
}

#[test]
fn unsupported_configured_reasoning_falls_back_to_model_default() {
    let cfg = RuntimeConfig {
        reasoning: Some(REASONING_MINIMAL.to_string()),
        ..RuntimeConfig::default()
    };

    assert_eq!(
        effective_reasoning_for_model(&cfg, "openai", "gpt-5.5"),
        REASONING_MEDIUM
    );
}

#[test]
fn unsupported_configured_gemini_reasoning_is_rejected() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(std::sync::Arc::new(FakeInferenceEngine));

    let err = match Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_GEMINI.to_string(),
            default_model: "gemini-3.5-flash".to_string(),
            reasoning: Some(REASONING_XHIGH.to_string()),
            ..RuntimeConfig::default()
        },
    ) {
        Ok(_) => panic!("expected unsupported Gemini reasoning to be rejected"),
        Err(err) => err,
    };

    assert!(
        err.to_string().contains(
            "model roder/gemini/gemini-3.5-flash does not support reasoning effort xhigh"
        )
    );
}

#[tokio::test]
async fn selecting_none_for_non_reasoning_model_preserves_stored_preference() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingProviderEngine {
        provider_id: roder_api::catalog::PROVIDER_ANTHROPIC.to_string(),
        request: Arc::new(StdMutex::new(None)),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            reasoning: Some(REASONING_HIGH.to_string()),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();

    let cfg = runtime
        .select_provider(
            roder_api::catalog::PROVIDER_ANTHROPIC.to_string(),
            Some("claude-haiku-4-5-20251001".to_string()),
            Some(REASONING_NONE.to_string()),
        )
        .await
        .unwrap();

    assert_eq!(cfg.reasoning.as_deref(), Some(REASONING_HIGH));
    assert_eq!(runtime.effective_reasoning().await, REASONING_NONE);
}

#[tokio::test]
async fn selecting_none_for_model_that_supports_none_updates_preference() {
    let runtime = Runtime::new(
        Runtime::fake().unwrap().registry,
        RuntimeConfig {
            reasoning: Some(REASONING_HIGH.to_string()),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();

    let cfg = runtime
        .select_provider(
            roder_api::catalog::PROVIDER_MOCK.to_string(),
            Some("mock".to_string()),
            Some(REASONING_NONE.to_string()),
        )
        .await
        .unwrap();

    assert_eq!(cfg.reasoning.as_deref(), Some(REASONING_NONE));
}

#[test]
fn parallel_tool_calls_default_on_with_model_override() {
    assert!(parallel_tool_calls_for_model(
        &RuntimeConfig::default(),
        "mock",
        "custom-model"
    ));

    let cfg = RuntimeConfig {
        model_parallel_tool_calls: std::collections::HashMap::from([(
            ModelRef::roder("mock", "custom-model"),
            false,
        )]),
        ..RuntimeConfig::default()
    };

    assert!(!parallel_tool_calls_for_model(&cfg, "mock", "custom-model"));
    assert!(parallel_tool_calls_for_model(&cfg, "mock", "other-model"));
    assert!(parallel_tool_calls_for_model(
        &cfg,
        "openai",
        "custom-model"
    ));
}

#[test]
fn profile_parallel_tool_calls_applies_between_config_and_default() {
    let key = ModelRef::roder("openai", "gpt-5.5");
    let cfg = RuntimeConfig {
        model_profiles: std::collections::HashMap::from([(
            key.clone(),
            test_model_profile("gpt-5.5"),
        )]),
        ..RuntimeConfig::default()
    };

    assert!(!parallel_tool_calls_for_model(&cfg, "openai", "gpt-5.5"));

    let cfg = RuntimeConfig {
        model_parallel_tool_calls: std::collections::HashMap::from([(key, true)]),
        ..cfg
    };

    assert!(parallel_tool_calls_for_model(&cfg, "openai", "gpt-5.5"));
}

#[tokio::test]
async fn turn_completed_reports_terminal_step_finish_reason() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(ToolThenStopEngine {
        calls: StdMutex::new(0),
    }));
    builder.tool_contributor(Arc::new(WriteFileContributor));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                policy_mode: PolicyMode::Bypass,
                agent_swarm_mode: false,
                ultra_mode: false,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-finish-reason".to_string(),
            message: "write then finish".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle {
                system: None,
                developer: None,
                developer_context: None,
            },
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let completed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(event) => break event,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    // The mid-turn tool_use stop reason must not leak; the terminal
    // end_turn step decides the turn's finish reason.
    assert_eq!(completed.finish_reason.as_deref(), Some("stop"));
}

/// A provider that runs its own agent loop (Claude Code) commits each text
/// block as an id-less assistant message mid-stream.
#[tokio::test]
async fn id_less_assistant_segments_persist_as_separate_messages() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SegmentedTextEngine));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                policy_mode: PolicyMode::Bypass,
                agent_swarm_mode: false,
                ultra_mode: false,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-segments".to_string(),
            message: "go".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle {
                system: None,
                developer: None,
                developer_context: None,
            },
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let (messages, metadata) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut messages = Vec::new();
        let mut metadata = 0;
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TranscriptItemAppended(event) => match event.item {
                    Some(TranscriptItem::AssistantMessage(message)) => messages.push(message.text),
                    Some(TranscriptItem::ProviderMetadata(value))
                        if value.get("output").is_some() =>
                    {
                        metadata += 1
                    }
                    _ => {}
                },
                RoderEvent::TurnCompleted(_) => break (messages, metadata),
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    // Identical segments are distinct messages; only the uncommitted tail is
    // persisted at completion, and no raw output is kept for replay.
    assert_eq!(messages, ["Checking.", "Checking.", "Done."]);
    assert_eq!(metadata, 0);
}
