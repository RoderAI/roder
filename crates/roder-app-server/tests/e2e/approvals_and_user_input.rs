use super::*;

#[tokio::test]
async fn protocol_notifications_surface_tool_approval_requests_and_resolution() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(ApprovalRequiredEngine {
        calls: Mutex::new(0),
    }));
    builder.tool_contributor(roder_tools::builtin_coding_tools_contributor(".").unwrap());
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let _started = start_turn(&client, &thread_start.thread.id, "what branch are you on?").await;

    let approval = wait_for_notification(
        &mut notifications,
        "thread/approvalRequested",
        Some(&thread_start.thread.id),
    )
    .await;
    assert!(approval.params["turnId"].as_str().is_some());
    assert_eq!(approval.params["approvalId"], "approval-shell-1");
    assert_eq!(approval.params["toolId"], "approval-shell-1");
    assert_eq!(approval.params["toolName"], "shell");

    let waiting_status = wait_for_notification(
        &mut notifications,
        "thread/status/changed",
        Some(&thread_start.thread.id),
    )
    .await;
    assert_eq!(waiting_status.params["status"]["type"], "running");
    assert_eq!(
        waiting_status.params["status"]["activeFlags"],
        serde_json::json!(["approvalRequired"])
    );

    let read_waiting: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_start.thread.id.clone(),
            include_turns: false,
        },
    )
    .await;
    assert_eq!(
        read_waiting
            .thread
            .expect("thread/read returns waiting thread")
            .status
            .active_flags,
        vec!["approvalRequired".to_string()]
    );

    let listed_waiting: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: None,
            cursor: None,
        },
    )
    .await;
    let listed_thread = listed_waiting
        .data
        .iter()
        .find(|thread| thread.id == thread_start.thread.id)
        .expect("thread/list includes waiting thread");
    assert_eq!(
        listed_thread.status.active_flags,
        vec!["approvalRequired".to_string()]
    );

    let resolved: ThreadResolveApprovalResult = rpc_expect_ok(
        &client,
        "thread/resolve_approval",
        ThreadResolveApprovalParams {
            approval_id: "approval-shell-1".to_string(),
            approved: false,
        },
    )
    .await;
    assert!(resolved.resolved);

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/approvalResolved",
        Some(&thread_start.thread.id),
    )
    .await;
    assert_eq!(
        resolved_notification.params["approvalId"],
        "approval-shell-1"
    );
    assert_eq!(resolved_notification.params["approved"], false);
}

#[tokio::test]
async fn request_user_input_tool_waits_for_app_server_resolution() {
    let engine = Arc::new(UserInputEngine {
        calls: Mutex::new(0),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.tool_contributor(roder_tools::builtin_coding_tools_contributor(".").unwrap());
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let _started = start_turn(&client, &thread_start.thread.id, "ask me").await;

    let requested_notification = wait_for_notification(
        &mut notifications,
        "thread/userInputRequested",
        Some(&thread_start.thread.id),
    )
    .await;
    assert_eq!(requested_notification.params["questions"][0]["id"], "mode");
    assert!(
        requested_notification.params["requestId"]
            .as_str()
            .is_some()
    );

    let mut request_id = None;
    for _ in 0..20 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::UserInputRequested(event) = envelope.event {
            assert_eq!(event.questions[0]["id"], "mode");
            request_id = Some(event.request_id);
            break;
        }
    }
    let request_id = request_id.expect("missing user input request event");
    assert_eq!(
        requested_notification.params["requestId"].as_str(),
        Some(request_id.as_str())
    );

    let resolved: ThreadResolveUserInputResult = rpc_expect_ok(
        &client,
        "thread/resolve_user_input",
        ThreadResolveUserInputParams {
            request_id: request_id.clone(),
            answers: serde_json::json!({ "mode": "Safe" }),
        },
    )
    .await;
    assert!(resolved.resolved);

    let resolved_notification = wait_for_notification(
        &mut notifications,
        "thread/userInputResolved",
        Some(&thread_start.thread.id),
    )
    .await;
    assert_eq!(resolved_notification.params["requestId"], request_id);
    assert_eq!(resolved_notification.params["answers"]["mode"], "Safe");

    let mut saw_resolved = false;
    let mut saw_turn_completed = false;
    for _ in 0..30 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        match envelope.event {
            roder_api::events::RoderEvent::UserInputResolved(event) => {
                saw_resolved = event.request_id == request_id && event.answers["mode"] == "Safe";
            }
            roder_api::events::RoderEvent::TurnCompleted(_) => {
                saw_turn_completed = true;
                break;
            }
            _ => {}
        }
    }

    assert!(saw_resolved);
    assert!(saw_turn_completed);
}
