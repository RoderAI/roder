use super::*;

#[tokio::test]
async fn thread_external_tools_are_advertised_and_shadow_builtins() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-thread-external-tools-{}",
        uuid::Uuid::new_v4()
    ));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SwitchCaptureEngine {
        requests: requests.clone(),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    builder.tool_contributor(Arc::new(ProfileToolContributor));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());

    let external_tools = vec![
        ToolSpec {
            name: "acme_lookup".to_string(),
            description: "Look up Acme workspace state.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolSpec {
            name: "edit".to_string(),
            description: "Host-managed edit.".to_string(),
            parameters: serde_json::json!({ "type": "object" }),
        },
    ];
    let request =
        captured_thread_override_request(&runtime, &requests, Vec::new(), None, external_tools)
            .await;

    let acme = request
        .tools
        .iter()
        .find(|tool| tool.name == "acme_lookup")
        .expect("external tool advertised");
    assert_eq!(acme.description, "Look up Acme workspace state.");
    assert_eq!(acme.parameters["required"][0], "query");
    let edits = request
        .tools
        .iter()
        .filter(|tool| tool.name == "edit")
        .collect::<Vec<_>>();
    assert_eq!(edits.len(), 1, "external edit shadows the builtin");
    assert_eq!(edits[0].description, "Host-managed edit.");

    let plain =
        captured_thread_override_request(&runtime, &requests, Vec::new(), None, Vec::new()).await;
    assert!(plain.tools.iter().all(|tool| tool.name != "acme_lookup"));
    let plain_edit = plain
        .tools
        .iter()
        .find(|tool| tool.name == "edit")
        .expect("builtin edit advertised on plain thread");
    assert_eq!(plain_edit.description, "edit test tool");

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn model_selection_reads_and_updates_metadata_without_loading_history() {
    let thread_root = tempfile::tempdir().unwrap();
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SwitchCaptureEngine {
        requests: Arc::new(StdMutex::new(Vec::new())),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.path().to_path_buf(),
    }));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let thread = runtime
        .create_thread(Some("Metadata-only model switch".to_string()))
        .await
        .unwrap();
    let dir = thread_root.path().join(&thread.thread_id);
    // Invalid history makes any accidental full-snapshot read fail.
    for file in ["events.jsonl", "item_events.jsonl", "extension_state.jsonl"] {
        tokio::fs::write(dir.join(file), b"history must not be read\n")
            .await
            .unwrap();
    }
    let selection = ModelSelectionMode::manual(
        roder_api::catalog::PROVIDER_MOCK.to_string(),
        "gpt-5.5".to_string(),
        Some("medium".to_string()),
    );

    runtime
        .set_thread_selection_mode(&thread.thread_id, selection.clone())
        .await
        .unwrap();
    assert_eq!(
        runtime
            .selection_mode_for_thread(&thread.thread_id)
            .await
            .unwrap(),
        Some(selection.clone())
    );
    let metadata = runtime
        .load_thread_metadata(&thread.thread_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(metadata.selection_mode, Some(selection));
    assert_eq!(metadata.provider, thread.provider);
    assert_eq!(metadata.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(metadata.title, thread.title);
    assert_eq!(metadata.workspace, thread.workspace);
    for file in ["events.jsonl", "item_events.jsonl", "extension_state.jsonl"] {
        assert_eq!(
            tokio::fs::read(dir.join(file)).await.unwrap(),
            b"history must not be read\n"
        );
    }
    assert!(
        runtime
            .set_thread_selection_mode(
                &"missing-thread".to_string(),
                ModelSelectionMode::manual("mock", "mock", None),
            )
            .await
            .unwrap_err()
            .to_string()
            .contains("thread not found")
    );
}

#[tokio::test]
async fn model_switch_injects_summary_and_records_profile_segments() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-model-switch-thread-{}",
        uuid::Uuid::new_v4()
    ));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SwitchCaptureEngine {
        requests: requests.clone(),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    builder.tool_contributor(Arc::new(ProfileToolContributor));
    let mut claude_profile = test_model_profile_for_provider(
        roder_api::catalog::PROVIDER_MOCK,
        "claude-haiku-4-5-20251001",
    );
    claude_profile.edit_tool = Some(EDIT_TOOL_EDIT.to_string());
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                model_profiles: std::collections::HashMap::from([
                    (
                        ModelRef::roder(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
                        test_model_profile_for_provider(
                            roder_api::catalog::PROVIDER_MOCK,
                            "gpt-5.5",
                        ),
                    ),
                    (
                        ModelRef::roder(
                            roder_api::catalog::PROVIDER_MOCK,
                            "claude-haiku-4-5-20251001",
                        ),
                        claude_profile,
                    ),
                ]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Model switch".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    for (message, model_override) in [
        ("first turn", None),
        ("second turn", Some("claude-haiku-4-5-20251001".to_string())),
    ] {
        let turn_id = runtime
            .start_turn(StartTurnRequest {
                thread_id: thread_id.clone(),
                message: message.to_string(),
                images: Vec::new(),
                provider_override: None,
                model_override,
                reasoning_override: None,
                workspace: test_workspace(),
                instructions: InstructionBundle::default(),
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
    }

    let captured = requests.lock().unwrap().clone();
    assert_eq!(captured.len(), 2);
    assert!(captured[1].transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message)
                if message.text.starts_with(MODEL_SWITCH_SUMMARY_PREFIX)
                    && message.text.contains("previous profile roder/mock/gpt-5.5")
                    && message
                        .text
                        .contains("Current profile roder/mock/claude-haiku-4-5-20251001")
                    && message.text.contains("Available tools now:")
        )
    }));

    let snapshot = runtime
        .thread_store
        .as_ref()
        .unwrap()
        .load_thread(&thread_id)
        .await
        .unwrap()
        .unwrap();
    let trace_segments = snapshot
        .turns
        .iter()
        .flat_map(|turn| &turn.items)
        .filter_map(|item| match item {
            TranscriptItem::ProviderMetadata(value)
                if value.get("kind").and_then(serde_json::Value::as_str)
                    == Some(MODEL_PROFILE_TRACE_KIND)
                    && value.get("segment").and_then(serde_json::Value::as_str)
                        == Some("assistant") =>
            {
                Some(value)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(trace_segments.len() >= 2);
    assert_eq!(
        trace_segments[0]
            .get("modelRef")
            .and_then(serde_json::Value::as_str),
        Some("roder/mock/gpt-5.5")
    );
    assert_eq!(
        trace_segments[0]
            .get("backend")
            .and_then(serde_json::Value::as_str),
        Some("roder")
    );
    assert_eq!(
        trace_segments[0]
            .get("provider")
            .and_then(serde_json::Value::as_str),
        Some("mock")
    );
    assert_eq!(
        trace_segments[0]
            .get("model")
            .and_then(serde_json::Value::as_str),
        Some("gpt-5.5")
    );
    assert!(trace_segments[0].get("providerFamily").is_none());
    let _ = std::fs::remove_dir_all(thread_root);
}

pub(super) struct CountingTaskTool {
    pub(super) calls: Arc<StdMutex<u32>>,
}

#[async_trait::async_trait]
impl ToolExecutor for CountingTaskTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "task".to_string(),
            description: "Dispatch a test subagent.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "description": { "type": "string" },
                    "prompt": { "type": "string" },
                    "parent_deadline_seconds": { "type": "integer" }
                },
                "required": ["description", "prompt"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        *self.calls.lock().unwrap() += 1;
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: "started child".to_string(),
            data: serde_json::json!({}),
            is_error: false,
        })
    }
}

#[tokio::test]
async fn runtime_profile_reaches_inference_request_and_turn_metadata() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                runtime_profile: RuntimeProfile::NonInteractive,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-profile".to_string(),
            message: "work unattended".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle {
                system: None,
                developer: Some("base developer".to_string()),
                developer_context: None,
            },
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let mut observed_profile = None;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnStarted(event) => {
                    observed_profile = Some(event.runtime_profile);
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(observed_profile, Some(RuntimeProfile::NonInteractive));
    let request = captured.lock().unwrap().clone().unwrap();
    assert_eq!(request.runtime.profile, RuntimeProfile::NonInteractive);
    let developer = request.instructions.developer.unwrap();
    assert!(developer.contains("base developer"));
    assert!(developer.contains("non-interactive profile"));
}

#[tokio::test]
async fn global_policy_mode_changes_do_not_create_runtime_thread_directory() {
    let workspace = runtime_test_workspace("global-policy-mode");
    let thread_root = workspace.join("threads");
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            workspace: Some(workspace.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    runtime
        .set_policy_mode(PolicyMode::AcceptAll, Some("test".to_string()))
        .await
        .unwrap();

    assert!(!thread_root.join("runtime").exists());
    let _ = std::fs::remove_dir_all(workspace);
}

pub(super) struct TestToolContributor {
    pub(super) tool: Arc<dyn ToolExecutor>,
}

impl ToolContributor for TestToolContributor {
    fn id(&self) -> String {
        "test-tool".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(self.tool.clone())
    }
}

#[tokio::test]
async fn agent_swarm_mode_override_is_per_thread() {
    let runtime = Runtime::fake().unwrap();
    let trigger = roder_api::subagents::AgentSwarmModeTrigger::Manual;

    // Off everywhere by default.
    assert!(
        !runtime
            .effective_agent_swarm_mode_for_thread("thread-a")
            .await
    );
    assert!(
        !runtime
            .effective_agent_swarm_mode_for_thread("thread-b")
            .await
    );

    // Enabling on thread-a does not leak into thread-b.
    assert!(
        runtime
            .set_agent_swarm_mode_for_thread("thread-a", true, trigger)
            .await
    );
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

    // A per-thread `off` override wins over a runtime-global `on` default.
    runtime.set_agent_swarm_mode(true, trigger).await.unwrap();
    runtime
        .set_agent_swarm_mode_for_thread("thread-b", false, trigger)
        .await;
    assert!(
        !runtime
            .effective_agent_swarm_mode_for_thread("thread-b")
            .await,
        "explicit per-thread off overrides the global on default"
    );
    // A thread with no override still follows the global default.
    assert!(
        runtime
            .effective_agent_swarm_mode_for_thread("thread-c")
            .await,
        "threads without an override follow the runtime-global default"
    );
}

#[tokio::test]
async fn set_agent_swarm_mode_for_thread_emits_event_with_real_thread_id() {
    let runtime = Runtime::fake().unwrap();
    let mut events = runtime.subscribe_events();
    runtime
        .set_agent_swarm_mode_for_thread(
            "thread-xyz",
            true,
            roder_api::subagents::AgentSwarmModeTrigger::Task,
        )
        .await;
    let mut saw = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let RoderEvent::AgentSwarmModeChanged(event) = envelope.event {
            assert_eq!(event.thread_id, "thread-xyz");
            assert!(event.enabled);
            assert_eq!(
                event.trigger,
                roder_api::subagents::AgentSwarmModeTrigger::Task
            );
            saw = true;
            break;
        }
    }
    assert!(
        saw,
        "expected an AgentSwarmModeChanged event for the thread"
    );
}

#[tokio::test]
async fn ultra_mode_override_is_per_thread() {
    let runtime = Runtime::fake().unwrap();
    let trigger = roder_api::subagents::UltraModeTrigger::Manual;

    assert!(!runtime.effective_ultra_mode_for_thread("thread-a").await);
    assert!(!runtime.effective_ultra_mode_for_thread("thread-b").await);

    assert!(
        runtime
            .set_ultra_mode_for_thread("thread-a", true, trigger)
            .await
    );
    assert!(runtime.effective_ultra_mode_for_thread("thread-a").await);
    assert!(!runtime.effective_ultra_mode_for_thread("thread-b").await);

    runtime.set_ultra_mode(true, trigger).await.unwrap();
    runtime
        .set_ultra_mode_for_thread("thread-b", false, trigger)
        .await;
    assert!(
        !runtime.effective_ultra_mode_for_thread("thread-b").await,
        "explicit per-thread off overrides the global on default"
    );
    assert!(
        runtime.effective_ultra_mode_for_thread("thread-c").await,
        "threads without an override follow the runtime-global default"
    );
}

#[tokio::test]
async fn set_ultra_mode_for_thread_emits_event_with_real_thread_id() {
    let runtime = Runtime::fake().unwrap();
    let mut events = runtime.subscribe_events();
    runtime
        .set_ultra_mode_for_thread(
            "thread-ultra",
            true,
            roder_api::subagents::UltraModeTrigger::Task,
        )
        .await;
    let mut saw = false;
    for _ in 0..8 {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let RoderEvent::UltraModeChanged(event) = envelope.event {
            assert_eq!(event.thread_id, "thread-ultra");
            assert!(event.enabled);
            assert_eq!(event.trigger, roder_api::subagents::UltraModeTrigger::Task);
            saw = true;
            break;
        }
    }
    assert!(saw, "expected an UltraModeChanged event for the thread");
}
