use super::*;

fn acme_lookup_external_tool() -> roder_api::tools::ToolSpec {
    roder_api::tools::ToolSpec {
        name: "acme_lookup".to_string(),
        description: "Look up Acme workspace state.".to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "query": { "type": "string" } },
            "required": ["query"]
        }),
    }
}

async fn start_external_tool_thread(client: &LocalAppClient) -> ThreadStartResult {
    let cwd = test_cwd();
    let workspace = create_workspace_for_path(client, std::path::Path::new(&cwd)).await;
    rpc_expect_ok(
        client,
        "thread/start",
        ThreadStartParams {
            selection: None,
            model: None,
            model_provider: None,
            reasoning: None,
            workspace_id: workspace.workspace_id,
            root_id: Some(workspace.root_id),
            cwd: Some(cwd),
            tool_allowlist: None,
            service_tier: None,
            developer_instructions: None,
            external_tools: Some(vec![acme_lookup_external_tool()]),
            mcp_auth_token: None,
            runner: None,
            ephemeral: false,
        },
    )
    .await
}

#[tokio::test]
async fn external_tool_call_round_trips_through_tools_resolve() {
    let runtime = external_tool_runtime(RuntimeConfig::default());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    let started = start_external_tool_thread(&client).await;
    assert_eq!(started.thread.external_tools.len(), 1);
    assert_eq!(started.thread.external_tools[0].name, "acme_lookup");
    let _turn = start_turn(&client, &started.thread.id, "FAKE_EXTERNAL_TOOL lookup").await;

    let requested = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionRequested",
        Some(&started.thread.id),
    )
    .await;
    let request_id = requested.params["requestId"]
        .as_str()
        .expect("requestId")
        .to_string();
    assert_eq!(requested.params["call"]["id"], "fake-external-tool");
    assert_eq!(requested.params["call"]["name"], "acme_lookup");
    assert_eq!(
        requested.params["call"]["arguments"]["query"],
        "thread status"
    );

    let resolved: ToolsResolveResult = rpc_expect_ok(
        &client,
        "tools/resolve",
        ToolsResolveParams {
            executor: None,
            turn_id: None,
            request_id: request_id.clone(),
            output: "2 open threads".to_string(),
            is_error: false,
        },
    )
    .await;
    assert!(resolved.resolved);

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionResolved",
        Some(&started.thread.id),
    )
    .await;
    assert_eq!(resolved_notification.params["requestId"], request_id);
    assert_eq!(resolved_notification.params["outcome"], "resolved");
    assert_eq!(resolved_notification.params["isError"], false);

    let mut saw_tool_result = false;
    let mut saw_turn_completed = false;
    for _ in 0..40 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        match envelope.event {
            roder_api::events::RoderEvent::ToolCallCompleted(event)
                if event.tool_name.as_deref() == Some("acme_lookup") =>
            {
                assert_eq!(event.output.as_deref(), Some("2 open threads"));
                assert!(!event.is_error);
                saw_tool_result = true;
            }
            roder_api::events::RoderEvent::TurnCompleted(_) => {
                saw_turn_completed = true;
                break;
            }
            _ => {}
        }
    }
    assert!(saw_tool_result, "tool result did not reach the transcript");
    assert!(saw_turn_completed, "turn did not continue after resolve");
}

#[tokio::test]
async fn external_tool_call_times_out_into_error_result() {
    let runtime = external_tool_runtime(RuntimeConfig {
        external_tool_timeout_seconds: 0,
        ..RuntimeConfig::default()
    });
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    let started = start_external_tool_thread(&client).await;
    let _turn = start_turn(&client, &started.thread.id, "FAKE_EXTERNAL_TOOL lookup").await;

    let requested = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionRequested",
        Some(&started.thread.id),
    )
    .await;
    let request_id = requested.params["requestId"]
        .as_str()
        .expect("requestId")
        .to_string();

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionResolved",
        Some(&started.thread.id),
    )
    .await;
    assert_eq!(resolved_notification.params["requestId"], request_id);
    assert_eq!(resolved_notification.params["outcome"], "timedOut");
    assert_eq!(resolved_notification.params["isError"], true);

    let mut saw_timeout_result = false;
    let mut saw_turn_completed = false;
    for _ in 0..40 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        match envelope.event {
            roder_api::events::RoderEvent::ToolCallCompleted(event)
                if event.tool_name.as_deref() == Some("acme_lookup") =>
            {
                assert!(event.is_error);
                assert!(event.output.unwrap_or_default().contains("timed out"));
                saw_timeout_result = true;
            }
            roder_api::events::RoderEvent::TurnCompleted(_) => {
                saw_turn_completed = true;
                break;
            }
            _ => {}
        }
    }
    assert!(
        saw_timeout_result,
        "timeout did not produce an error result"
    );
    assert!(saw_turn_completed, "turn did not continue after timeout");

    let late: ToolsResolveResult = rpc_expect_ok(
        &client,
        "tools/resolve",
        ToolsResolveParams {
            executor: None,
            turn_id: None,
            request_id,
            output: "too late".to_string(),
            is_error: false,
        },
    )
    .await;
    assert!(!late.resolved);
}

#[tokio::test]
async fn turn_interrupt_cancels_pending_external_tool_call() {
    let runtime = external_tool_runtime(RuntimeConfig::default());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let started = start_external_tool_thread(&client).await;
    let turn = start_turn(&client, &started.thread.id, "FAKE_EXTERNAL_TOOL lookup").await;

    let requested = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionRequested",
        Some(&started.thread.id),
    )
    .await;
    let request_id = requested.params["requestId"]
        .as_str()
        .expect("requestId")
        .to_string();

    let _interrupted: TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id: started.thread.id.clone(),
            turn_id: Some(turn.turn_id.clone()),
        },
    )
    .await;

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/toolExecutionResolved",
        Some(&started.thread.id),
    )
    .await;
    assert_eq!(resolved_notification.params["requestId"], request_id);
    assert_eq!(resolved_notification.params["outcome"], "cancelled");
    assert_eq!(resolved_notification.params["isError"], true);

    let late: ToolsResolveResult = rpc_expect_ok(
        &client,
        "tools/resolve",
        ToolsResolveParams {
            executor: None,
            turn_id: None,
            request_id,
            output: "too late".to_string(),
            is_error: false,
        },
    )
    .await;
    assert!(!late.resolved, "cancelled request must not stay pending");
}
