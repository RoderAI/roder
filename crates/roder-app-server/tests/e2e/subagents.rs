use super::*;

fn subagent_runtime() -> Arc<Runtime> {
    subagent_runtime_with_options(
        InProcessDispatcherConfig::default().default_timeout_seconds,
        false,
    )
}

fn subagent_runtime_with_options(default_timeout_seconds: u64, hang_child: bool) -> Arc<Runtime> {
    subagent_runtime_with_store(default_timeout_seconds, hang_child, None)
}

fn subagent_runtime_with_store(
    default_timeout_seconds: u64,
    hang_child: bool,
    store: Option<Arc<dyn ThreadStoreFactory>>,
) -> Arc<Runtime> {
    let engine = Arc::new(TaskCallingEngine::new(hang_child));
    let mut engines = InferenceEngineRegistry::new();
    engines.insert(engine.clone());
    let mut parent_tools = roder_api::tools::ToolRegistry::default();
    roder_tools::echo_tool_contributor()
        .contribute(&mut parent_tools)
        .unwrap();
    let dispatcher = Arc::new(
        InProcessDispatcher::new(
            InProcessDispatcherConfig {
                default_agent: "explore".to_string(),
                default_provider: Some(PROVIDER_MOCK.to_string()),
                default_model: "mock".to_string(),
                max_depth: 1,
                default_timeout_seconds,
                ..InProcessDispatcherConfig::default()
            },
            vec![SubagentDefinition {
                agent_type: "explore".to_string(),
                description: "Explore the workspace".to_string(),
                tools: vec!["echo".to_string()],
                model: None,
                system_prompt: Some("SECRET-SYSTEM-PROMPT".to_string()),
                permission_mode: SubagentPermissionMode::ReadOnly,
                max_turns: Some(1),
                max_result_chars: Some(1000),
            }],
            engines,
            parent_tools,
        )
        .unwrap(),
    );

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.tool_contributor(roder_tools::echo_tool_contributor());
    if let Some(store) = store {
        builder.thread_store_factory(store);
    }
    builder
        .install(SubagentsExtension::new(dispatcher))
        .unwrap();
    Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap())
}

#[tokio::test]
async fn task_tool_emits_subagent_events_before_tool_completion() {
    let runtime = subagent_runtime();
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let thread_start = start_thread(&client).await;
    let started = start_turn(&client, &thread_start.thread.id, "delegate this").await;

    let mut kinds = Vec::new();
    let mut child_parent_ids = Vec::new();
    for _ in 0..40 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        kinds.push(envelope.kind.clone());
        match envelope.event {
            roder_api::events::RoderEvent::SubagentStarted(started) => {
                child_parent_ids.push((started.parent_thread_id, started.parent_turn_id));
            }
            roder_api::events::RoderEvent::SubagentCompleted(completed) => {
                child_parent_ids.push((completed.parent_thread_id, completed.parent_turn_id));
            }
            roder_api::events::RoderEvent::SubagentTraceCreated(created) => {
                child_parent_ids.push((
                    created.summary.parent.thread_id,
                    created.summary.parent.turn_id,
                ));
            }
            roder_api::events::RoderEvent::SubagentTraceCompleted(completed) => {
                child_parent_ids.push((
                    completed.summary.parent.thread_id,
                    completed.summary.parent.turn_id,
                ));
            }
            _ => {}
        }
        if envelope.kind == "turn.completed" {
            break;
        }
    }

    let trace_created = position(&kinds, "turn/subagentTraceCreated");
    let trace_completed = position(&kinds, "turn/subagentTraceCompleted");
    let subagent_started = position(&kinds, "subagent.started");
    let subagent_completed = position(&kinds, "subagent.completed");
    let tool_completed = position(&kinds, "tool.call_completed");
    assert!(trace_created < trace_completed, "{kinds:?}");
    assert!(trace_completed < tool_completed, "{kinds:?}");
    assert!(subagent_started < subagent_completed, "{kinds:?}");
    assert!(subagent_completed < tool_completed, "{kinds:?}");
    assert!(
        position(&kinds, "turn.completed") > tool_completed,
        "{kinds:?}"
    );
    assert!(
        child_parent_ids
            .iter()
            .all(|(thread_id, turn_id)| thread_id == &thread_start.thread.id
                && turn_id == &started.turn_id),
        "subagent events should carry parent ids: {child_parent_ids:?}"
    );
}

#[tokio::test]
async fn subagent_trace_methods_list_read_and_stream_notifications() {
    let store: Arc<dyn ThreadStoreFactory> = Arc::new(RecordingThreadStoreFactory::default());
    let runtime = subagent_runtime_with_store(
        InProcessDispatcherConfig::default().default_timeout_seconds,
        false,
        Some(store),
    );
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let started = start_turn(&client, &thread_start.thread.id, "delegate this").await;

    let trace_notification =
        wait_for_notification(&mut notifications, "turn/subagentTraceCreated", None).await;
    assert_eq!(
        trace_notification.params["summary"]["parent"]["threadId"],
        thread_start.thread.id
    );
    assert_eq!(
        trace_notification.params["summary"]["parent"]["turnId"],
        started.turn_id
    );
    wait_for_event(&mut events, &thread_start.thread.id, "turn.completed").await;

    let traces: SubagentTracesListResult = rpc_expect_ok(
        &client,
        "turn/subagentTraces/list",
        SubagentTracesListParams {
            thread_id: thread_start.thread.id.clone(),
            turn_id: started.turn_id.clone(),
        },
    )
    .await;
    assert_eq!(traces.traces.len(), 1);
    assert_eq!(traces.traces[0].parent.thread_id, thread_start.thread.id);
    assert_eq!(traces.traces[0].parent.turn_id, started.turn_id);

    let page: SubagentTraceReadResult = rpc_expect_ok(
        &client,
        "turn/subagentTrace/read",
        SubagentTraceReadParams {
            thread_id: thread_start.thread.id,
            trace_id: traces.traces[0].trace_id.clone(),
            offset: 0,
            limit: Some(1),
        },
    )
    .await;
    assert_eq!(page.trace_id, traces.traces[0].trace_id);
    assert_eq!(page.events.len(), 1);
    assert!(page.next_offset.is_none());
}

#[tokio::test]
async fn agents_list_returns_public_subagent_summaries() {
    let runtime = subagent_runtime();
    let client = start_server_with(runtime);

    let agents: AgentsListResult = request(&client, "agents/list", None).await;
    assert_eq!(agents.agents.len(), 1);
    assert_eq!(agents.agents[0].agent_type, "explore");
    assert_eq!(agents.agents[0].tools, vec!["echo".to_string()]);

    let serialized = serde_json::to_string(&agents).unwrap();
    assert!(!serialized.contains("SECRET-SYSTEM-PROMPT"));
}

#[tokio::test]
async fn subagent_failed_events_redact_private_agent_material() {
    let runtime = subagent_runtime_with_options(1, true);
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let thread_start = start_thread(&client).await;
    let _: TurnStartResult = start_turn(&client, &thread_start.thread.id, "delegate this").await;

    let failed = loop {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.kind == "subagent.failed" {
            break envelope;
        }
    };
    let serialized = serde_json::to_string(&failed).unwrap();

    assert!(serialized.contains("timeout"));
    assert!(!serialized.contains("SECRET-SYSTEM-PROMPT"));
    assert!(!serialized.contains("Report the relevant finding"));
}
