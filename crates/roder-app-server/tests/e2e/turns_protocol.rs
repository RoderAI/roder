use super::*;

#[tokio::test]
async fn protocol_contract_turn_methods_and_notifications_match_protocol_contract() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    let started: serde_json::Value = request(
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
    let thread_id = started["thread"]["id"]
        .as_str()
        .expect("thread/start returns thread.id")
        .to_string();
    let thread_started =
        wait_for_notification(&mut notifications, "thread/started", Some(&thread_id)).await;
    assert_eq!(thread_started.params["thread"]["id"], thread_id);
    assert_eq!(thread_started.params["thread"]["status"]["type"], "idle");

    let turn: serde_json::Value = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": thread_id,
            "input": [{ "type": "text", "text": "hello" }]
        })),
    )
    .await;
    let turn_id = turn["turnId"]
        .as_str()
        .expect("turn/start returns turnId")
        .to_string();

    let mut methods = Vec::new();
    let mut saw_delta = false;
    let mut saw_item_completed = false;
    let mut saw_status_active = false;
    for _ in 0..20 {
        let notification = tokio::time::timeout(Duration::from_secs(2), notifications.recv())
            .await
            .unwrap()
            .unwrap();
        methods.push(notification.method.clone());
        match notification.method.as_str() {
            "turn/started" => {
                assert_eq!(notification.params["threadId"], thread_id);
                assert_eq!(notification.params["turn"]["id"], turn_id);
                assert_eq!(notification.params["turn"]["status"], "inProgress");
            }
            "item/agentMessage/delta" => {
                assert_eq!(notification.params["threadId"], thread_id);
                assert_eq!(notification.params["turnId"], turn_id);
                assert!(notification.params["event"]["itemId"].as_str().is_some());
                assert!(
                    notification.params["event"]["delta"]["delta"]
                        .as_str()
                        .is_some()
                );
                saw_delta = true;
            }
            "item/completed" => {
                assert_eq!(notification.params["threadId"], thread_id);
                assert_eq!(notification.params["turnId"], turn_id);
                assert!(
                    notification.params["event"]["item"]["type"]
                        .as_str()
                        .is_some()
                );
                saw_item_completed = true;
            }
            "thread/status/changed" if notification.params["status"]["type"] == "running" => {
                assert_eq!(notification.params["status"]["activeTurnId"], turn_id);
                assert_eq!(
                    notification.params["status"]["activeFlags"],
                    serde_json::json!([])
                );
                saw_status_active = true;
            }
            "turn/completed" => {
                assert_eq!(notification.params["threadId"], thread_id);
                assert_eq!(notification.params["turn"]["id"], turn_id);
                assert!(notification.params["turn"]["status"].as_str().is_some());
                break;
            }
            _ => {}
        }
    }

    assert!(methods.iter().any(|method| method == "turn/started"));
    assert!(saw_delta, "missing agent delta notification: {methods:?}");
    assert!(
        saw_item_completed,
        "missing item completion notification: {methods:?}"
    );
    assert!(
        saw_status_active,
        "missing active status notification: {methods:?}"
    );
    assert!(methods.iter().any(|method| method == "turn/completed"));
}

#[tokio::test]
async fn protocol_contract_turn_interrupt_without_turn_id_uses_runtime_active_turn() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let server = Arc::new(app_server(Arc::clone(&runtime)));
    let client = LocalAppClient::new(server);

    let metadata = runtime
        .create_thread_with(CreateThreadRequest {
            title: None,
            workspace: "/tmp".to_string(),
            workspace_id: None,
            root_id: None,
            provider: Some(PROVIDER_MOCK.to_string()),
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
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: metadata.thread_id.clone(),
            message: "wait".to_string(),
            images: Vec::new(),
            provider_override: Some(PROVIDER_MOCK.to_string()),
            model_override: Some("mock".to_string()),
            reasoning_override: None,
            workspace: "/tmp".to_string(),
            instructions: default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let interrupted: TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id: metadata.thread_id,
            turn_id: None,
        },
    )
    .await;

    assert_eq!(interrupted.turn_id.as_deref(), Some(turn_id.as_str()));
}

#[tokio::test]
async fn turn_usage_cache_metrics_are_exposed_on_notifications_and_thread_metadata() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(UsageReportingEngine));
    builder.thread_store_factory(Arc::new(RecordingThreadStoreFactory::default()));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let thread = start_thread(&client).await;
    let thread_id = thread.thread.id.clone();
    let turn = start_turn(&client, &thread_id, "record usage").await;

    let completed =
        wait_for_notification(&mut notifications, "turn/completed", Some(&thread_id)).await;

    assert_eq!(completed.params["turn"]["id"], turn.turn_id);
    assert_eq!(completed.params["turn"]["finishReason"], "stop");
    assert_eq!(completed.params["turn"]["usage"]["prompt_tokens"], 100);
    assert_eq!(
        completed.params["turn"]["usage"]["cached_prompt_tokens"],
        92
    );
    assert_eq!(
        completed.params["turn"]["usage"]["cache_creation_prompt_tokens"],
        5
    );
    assert!(
        (completed.params["turn"]["usage"]["cache_hit_rate"]
            .as_f64()
            .unwrap()
            - 0.92)
            .abs()
            < f64::EPSILON
    );

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id,
            include_turns: true,
        },
    )
    .await;
    let thread = read.thread.expect("thread/read returns persisted thread");
    let usage = thread.usage.expect("thread metadata includes usage");
    assert_eq!(usage.prompt_tokens, 100);
    assert_eq!(usage.cached_prompt_tokens, 92);
    assert_eq!(usage.cache_creation_prompt_tokens, 5);
    assert!((usage.cache_hit_rate.unwrap() - 0.92).abs() < f64::EPSILON);
    assert_eq!(
        thread.turns.unwrap()[0]
            .usage
            .as_ref()
            .unwrap()
            .cached_prompt_tokens,
        92
    );
}

#[tokio::test]
async fn protocol_contract_turn_interrupt_uses_active_turn_when_turn_id_is_omitted() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    let started: serde_json::Value = request(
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
    let thread_id = started["thread"]["id"]
        .as_str()
        .expect("thread/start returns thread.id")
        .to_string();

    let turn: serde_json::Value = request(
        &client,
        "turn/start",
        Some(serde_json::json!({
            "threadId": thread_id,
            "input": [{ "type": "text", "text": "wait" }]
        })),
    )
    .await;
    let turn_id = turn["turnId"]
        .as_str()
        .expect("turn/start returns turnId")
        .to_string();

    let steered: serde_json::Value = request(
        &client,
        "turn/steer",
        Some(serde_json::json!({
            "threadId": thread_id,
            "expectedTurnId": turn_id,
            "input": [{ "type": "text", "text": "follow up" }]
        })),
    )
    .await;
    assert_eq!(steered["turnId"].as_str(), Some(turn_id.as_str()));

    let interrupted: serde_json::Value = request(
        &client,
        "turn/interrupt",
        Some(serde_json::json!({
            "threadId": thread_id
        })),
    )
    .await;
    assert_eq!(interrupted["turnId"], turn_id);
}
