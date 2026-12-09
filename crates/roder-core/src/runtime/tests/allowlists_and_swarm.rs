use super::*;

#[tokio::test]
async fn thread_tool_allowlist_filters_only_that_thread() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root =
        std::env::temp_dir().join(format!("roder-thread-allowlist-{}", uuid::Uuid::new_v4()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SwitchCaptureEngine {
        requests: requests.clone(),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    builder.tool_contributor(Arc::new(ProfileToolContributor));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                model_profiles: std::collections::HashMap::from([(
                    ModelRef::roder(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
                    test_model_profile_for_provider(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
                )]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );

    let allowlisted = captured_thread_override_request(
        &runtime,
        &requests,
        vec!["edit".to_string()],
        None,
        Vec::new(),
    )
    .await;
    let unrestricted =
        captured_thread_override_request(&runtime, &requests, Vec::new(), None, Vec::new()).await;

    let allowlisted_names = allowlisted
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(allowlisted_names, vec!["edit"]);
    let unrestricted_names = unrestricted
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert!(unrestricted_names.contains(&"edit"));
    assert!(unrestricted_names.len() > 1);

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn runtime_and_thread_allowlists_intersect() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-allowlist-intersect-{}",
        uuid::Uuid::new_v4()
    ));
    let runtime = runtime_with_edit_allowlist(&requests, &thread_root);

    let request = captured_thread_override_request(
        &runtime,
        &requests,
        vec!["edit".to_string(), "write_file".to_string()],
        None,
        Vec::new(),
    )
    .await;

    // The thread allowlist must not re-enable tools the runtime allowlist bans.
    let names = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["edit"]);

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn route_tool_call_denies_tools_outside_allowlists() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root =
        std::env::temp_dir().join(format!("roder-allowlist-dispatch-{}", uuid::Uuid::new_v4()));
    let runtime = runtime_with_edit_allowlist(&requests, &thread_root);
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Dispatch allowlist".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist: vec!["edit".to_string(), "write_file".to_string()],
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;

    // write_file is registered and on the thread allowlist but banned by the runtime allowlist.
    let result = runtime
        .route_tool_call(
            &thread_id,
            &"turn-allowlist-dispatch".to_string(),
            roder_api::inference::ToolCallCompleted {
                id: "call-1".to_string(),
                name: "write_file".to_string(),
                arguments: r#"{"path":"a.txt","content":"hi"}"#.to_string(),
            },
            None,
            None,
            None,
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert!(
        result
            .result
            .contains("not permitted by the tool allowlist"),
        "unexpected result: {}",
        result.result
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn route_tool_calls_denies_agent_swarm_mixed_with_other_tools() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root =
        std::env::temp_dir().join(format!("roder-swarm-exclusive-{}", uuid::Uuid::new_v4()));
    let runtime = runtime_with_edit_allowlist(&requests, &thread_root);

    // A response that mixes agent_swarm with another tool is denied wholesale:
    // both calls get an error result with retry guidance, and no tool runs.
    let results = runtime
        .route_tool_calls(
            &"thread-swarm".to_string(),
            &"turn-swarm".to_string(),
            vec![
                roder_api::inference::ToolCallCompleted {
                    id: "swarm-1".to_string(),
                    name: "agent_swarm".to_string(),
                    arguments: "{}".to_string(),
                },
                roder_api::inference::ToolCallCompleted {
                    id: "read-1".to_string(),
                    name: "read_file".to_string(),
                    arguments: "{}".to_string(),
                },
            ],
            true,
            None,
            None,
        )
        .await
        .unwrap();

    assert_eq!(results.len(), 2, "every tool_call_id must get a response");
    assert_eq!(results[0].id, "swarm-1");
    assert_eq!(results[1].id, "read-1");
    for result in &results {
        assert!(result.is_error);
        assert!(
            result.result.contains("only tool call"),
            "unexpected result: {}",
            result.result
        );
    }

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn route_tool_calls_emits_agent_swarm_started_event() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root =
        std::env::temp_dir().join(format!("roder-swarm-started-{}", uuid::Uuid::new_v4()));
    let runtime = runtime_with_edit_allowlist(&requests, &thread_root);
    let mut events = runtime.subscribe_events();

    // A single agent_swarm call (the valid shape) emits AgentSwarmStarted on
    // the event bus before dispatch, with the child count parsed from args.
    let _ = runtime
        .route_tool_calls(
            &"thread-swarm".to_string(),
            &"turn-swarm".to_string(),
            vec![roder_api::inference::ToolCallCompleted {
                id: "swarm-1".to_string(),
                name: "agent_swarm".to_string(),
                arguments: r#"{"description":"x","prompt_template":"Read {{item}}","items":["a.rs","b.rs"]}"#
                    .to_string(),
            }],
            true,
            None,
            None,
        )
        .await
        .unwrap();

    let mut started_child_count = None;
    for _ in 0..16 {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let RoderEvent::AgentSwarmStarted(event) = envelope.event {
            started_child_count = Some(event.child_count);
            assert_eq!(event.tool_id, "swarm-1");
            break;
        }
    }
    assert_eq!(started_child_count, Some(2));

    let _ = std::fs::remove_dir_all(thread_root);
}

#[test]
fn agent_swarm_child_count_sums_items_and_resumes() {
    assert_eq!(
        agent_swarm_child_count(r#"{"description":"x","items":["a","b","c"]}"#),
        3
    );
    assert_eq!(
        agent_swarm_child_count(
            r#"{"description":"x","items":["a"],"resume_agent_ids":{"id1":"continue"}}"#
        ),
        2
    );
    // Malformed input is lenient.
    assert_eq!(agent_swarm_child_count("not json"), 0);
}

#[test]
fn parse_swarm_counts_reads_summary_with_omitted_buckets() {
    let text =
        "<agent_swarm_result>\n<summary>completed: 2, failed: 1</summary>\n</agent_swarm_result>";
    assert_eq!(parse_swarm_counts(text), Some((2, 1, 0)));
    let text = "<agent_swarm_result>\n<summary>completed: 0</summary>\n</agent_swarm_result>";
    assert_eq!(parse_swarm_counts(text), Some((0, 0, 0)));
    // Not a swarm result.
    assert_eq!(parse_swarm_counts("just text"), None);
}

/// Signals when inference starts, then waits for `proceed` and fails the stream.
struct SignalledFailureEngine {
    started: tokio::sync::mpsc::UnboundedSender<()>,
    proceed: Arc<tokio::sync::Notify>,
}

#[async_trait::async_trait]
impl InferenceEngine for SignalledFailureEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let _ = self.started.send(());
        self.proceed.notified().await;
        anyhow::bail!("engine failed mid-turn")
    }
}

#[tokio::test]
async fn failed_turn_sweeps_pending_external_tool_calls() {
    let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
    let proceed = Arc::new(tokio::sync::Notify::new());
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SignalledFailureEngine {
        started: started_tx,
        proceed: proceed.clone(),
    }));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-sweep".to_string(),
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
    tokio::time::timeout(std::time::Duration::from_secs(5), started_rx.recv())
        .await
        .unwrap()
        .unwrap();

    let (tx, _pending_rx) = oneshot::channel();
    runtime.pending_external_tool_calls.lock().await.insert(
        "exttool-sweep-test".to_string(),
        PendingExternalToolCall {
            thread_id: "thread-sweep".to_string(),
            turn_id: turn_id.clone(),
            tool_id: "call-1".to_string(),
            tool_name: "acme_lookup".to_string(),
            tx,
        },
    );
    proceed.notify_one();

    let outcome = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if let RoderEvent::ExternalToolCallResolved(event) = envelope.event
                && event.request_id == "exttool-sweep-test"
            {
                break event.outcome;
            }
        }
    })
    .await
    .expect("turn failure must resolve pending external tool calls");
    assert_eq!(outcome, ExternalToolCallOutcome::Cancelled);
    assert!(runtime.pending_external_tool_calls.lock().await.is_empty());
}

#[tokio::test]
async fn thread_developer_instructions_layer_under_harness_prompt() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-thread-instructions-{}",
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

    let request = captured_thread_override_request(
        &runtime,
        &requests,
        Vec::new(),
        Some("You are embedded in a host app.".to_string()),
        Vec::new(),
    )
    .await;

    let system = request.instructions.system.expect("system instructions");
    assert!(system.starts_with("You are Roder"));
    let developer = request
        .instructions
        .developer
        .expect("developer instructions");
    assert!(developer.starts_with("You are embedded in a host app."));

    let plain =
        captured_thread_override_request(&runtime, &requests, Vec::new(), None, Vec::new()).await;
    // Without thread instructions the developer slot holds only harness
    // tool guidance, never the host text from the other thread.
    assert!(
        !plain
            .instructions
            .developer
            .as_deref()
            .unwrap_or_default()
            .contains("You are embedded in a host app.")
    );

    let _ = std::fs::remove_dir_all(thread_root);
}
