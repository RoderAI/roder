use super::*;

#[tokio::test]
async fn turn_start_selected_controls_override_defaults_for_next_turn() {
    let engine = Arc::new(TaskCallingEngine::new(false));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                reasoning: Some(REASONING_MEDIUM.to_string()),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime.clone());

    let started = start_thread(&client).await;

    let _: TurnStartResult = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "input": [{ "type": "text", "text": "hello" }],
            "modelProvider": PROVIDER_MOCK,
            "model": "gpt-5.5",
            "reasoning": REASONING_HIGH,
            "policyMode": "bypass"
        })),
    )
    .await;

    let request = wait_for_recorded_request(&engine).await;
    assert_eq!(request.model.provider, PROVIDER_MOCK);
    assert_eq!(request.model.model, "gpt-5.5");
    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_HIGH));
    assert_eq!(
        runtime
            .effective_policy_mode_for_thread(&started.thread.id)
            .await,
        PolicyMode::Bypass
    );
    assert_eq!(runtime.status().await.policy_mode, PolicyMode::Default);
}

#[tokio::test]
async fn protocol_turn_uses_thread_cwd_for_workspace_tools() {
    let root = std::env::temp_dir().join(format!("roder-thread-cwd-e2e-{}", uuid::Uuid::new_v4()));
    let process_workspace = root.join("process-workspace");
    let thread_workspace = root.join("thread-workspace");
    std::fs::create_dir_all(&process_workspace).unwrap();
    std::fs::create_dir_all(&thread_workspace).unwrap();
    std::fs::write(process_workspace.join("marker.txt"), "process marker").unwrap();
    std::fs::write(thread_workspace.join("marker.txt"), "thread marker").unwrap();

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(WorkspaceToolsEngine {
        calls: Mutex::new(0),
    }));
    builder.tool_contributor(
        roder_tools::builtin_coding_tools_contributor(&process_workspace).unwrap(),
    );
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(process_workspace.display().to_string()),
                policy_mode: PolicyMode::AcceptAll,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let workspace = create_workspace_for_path(&client, &thread_workspace).await;

    let started: ThreadStartResult = request(
        &client,
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": workspace.workspace_id,
            "rootId": workspace.root_id,
            "cwd": thread_workspace.display().to_string(),
            "ephemeral": false
        })),
    )
    .await;

    let _: TurnStartResult = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "input": [{ "type": "text", "text": "where are you?" }]
        })),
    )
    .await;

    let mut shell_output = None;
    let mut read_output = None;
    for _ in 0..30 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::ToolCallCompleted(event) = envelope.event {
            match event.tool_id.as_str() {
                "workspace-pwd" => shell_output = event.output,
                "workspace-read" => read_output = event.output,
                _ => {}
            }
            if shell_output.is_some() && read_output.is_some() {
                break;
            }
        }
    }

    let shell_output = shell_output.expect("missing shell tool output");
    assert!(
        shell_output.contains(&thread_workspace.display().to_string()),
        "shell should run in thread workspace {thread_workspace:?}, got {shell_output:?}"
    );
    assert!(
        !shell_output.contains(&process_workspace.display().to_string()),
        "shell leaked process workspace {process_workspace:?}: {shell_output:?}"
    );
    let read_output = read_output.expect("missing read_file tool output");
    assert!(read_output.contains("thread marker"));
    assert!(!read_output.contains("process marker"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn turn_start_passes_image_input_to_model_request() {
    let engine = Arc::new(ImageRecordingEngine {
        requests: Mutex::new(Vec::new()),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let started = start_thread(&client).await;
    let _: TurnStartResult = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "input": [
                { "type": "text", "text": "what do you see?" },
                { "type": "image", "imageUrl": "data:image/png;base64,YWJj" }
            ]
        })),
    )
    .await;

    let request = wait_for_image_recorded_request(&engine).await;
    let user_message = request
        .transcript
        .iter()
        .rev()
        .find_map(|item| match item {
            roder_api::transcript::TranscriptItem::UserMessage(message) => Some(message),
            _ => None,
        })
        .expect("user message in inference request");
    assert_eq!(user_message.text, "what do you see?");
    assert_eq!(user_message.images.len(), 1);
    assert_eq!(
        user_message.images[0].image_url,
        "data:image/png;base64,YWJj"
    );
}

#[tokio::test]
async fn turn_start_steers_live_turn_and_starts_again_after_teardown() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let thread = start_thread(&client).await.thread.id;
    let first = start_turn(&client, &thread, "first").await;
    let live = start_turn(&client, &thread, "while active").await;
    assert_eq!(live.turn_id, first.turn_id);
    let _: roder_protocol::TurnInterruptResult = request(
        &client,
        "turn/interrupt",
        Some(serde_json::json!({"threadId":thread,"turnId":first.turn_id})),
    )
    .await;
    wait_for_event(&mut events, &thread, "turn.interrupted").await;
    let next = start_turn(&client, &thread, "after teardown").await;
    assert_ne!(next.turn_id, first.turn_id);
}

#[tokio::test]
async fn turn_steer_requires_active_turn() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("turn/steer")),
            method: "turn/steer".to_string(),
            params: Some(
                serde_json::to_value(TurnSteerParams {
                    thread_id: "thread_missing".to_string(),
                    expected_turn_id: "turn_missing".to_string(),
                    input: text_input("change direction"),
                    prompt: None,
                })
                .unwrap(),
            ),
        })
        .await;

    assert!(response.result.is_none());
    let error = response.error.expect("missing steer error");
    assert_eq!(error.code, -32000);
    assert_eq!(error.message, "no active turn to steer");
}

#[tokio::test]
async fn turn_steer_accepts_active_turn() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let thread_start = start_thread(&client).await;
    let started = start_turn(&client, &thread_start.thread.id, "start").await;
    wait_for_event(&mut events, &thread_start.thread.id, "turn.started").await;

    let steered: TurnSteerResult = rpc_expect_ok(
        &client,
        "turn/steer",
        TurnSteerParams {
            thread_id: thread_start.thread.id.clone(),
            expected_turn_id: started.turn_id.clone(),
            input: text_input("change direction"),
            prompt: None,
        },
    )
    .await;
    assert_eq!(steered.turn_id, started.turn_id);

    let event = wait_for_event(&mut events, &thread_start.thread.id, "turn.steered").await;
    assert_eq!(event.turn_id.as_deref(), Some(started.turn_id.as_str()));

    let _: roder_protocol::TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id: thread_start.thread.id,
            turn_id: Some(started.turn_id),
        },
    )
    .await;
}
