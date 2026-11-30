use super::*;

#[tokio::test]
async fn thread_snapshots_reject_metadata_without_workspace() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-missing-workspace-metadata-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: None,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let thread_id = "legacy-missing-workspace".to_string();
    std::fs::create_dir_all(thread_root.join(&thread_id)).unwrap();
    std::fs::write(
        thread_root.join(&thread_id).join("metadata.json"),
        serde_json::json!({
            "threadId": thread_id.clone(),
            "title": "legacy missing workspace",
            "provider": PROVIDER_MOCK,
            "model": "mock",
            "created_at": "1970-01-01T00:00:00Z",
            "updated_at": "1970-01-01T00:00:00Z",
            "message_count": 0
        })
        .to_string(),
    )
    .unwrap();
    let client = start_server_with(runtime);

    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/read")),
            method: "thread/read".to_string(),
            params: Some(
                serde_json::to_value(ThreadReadParams {
                    thread_id: thread_id.clone(),
                    include_turns: false,
                })
                .unwrap(),
            ),
        })
        .await;

    let error = response
        .error
        .expect("thread/read should reject missing workspace metadata");
    assert_eq!(error.code, -32000);
    assert!(error.message.contains("thread metadata invalid"));

    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/list")),
            method: "thread/list".to_string(),
            params: Some(
                serde_json::to_value(ThreadListParams {
                    limit: None,
                    cursor: None,
                })
                .unwrap(),
            ),
        })
        .await;

    let error = response
        .error
        .expect("thread/list should reject missing workspace metadata");
    assert_eq!(error.code, -32000);
    assert!(error.message.contains("thread metadata invalid"));

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn thread_read_without_turns_uses_metadata_only_store_path() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(FailingThreadStoreFactory));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: "metadata-only-thread".to_string(),
            include_turns: false,
        },
    )
    .await;

    let thread = read.thread.expect("thread/read returns metadata thread");
    assert_eq!(thread.id, "metadata-only-thread");
    assert!(thread.turns.is_none());
}

#[tokio::test]
async fn thread_snapshots_overlay_runtime_active_turn_status() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let thread_start = start_thread(&client).await;
    let started = start_turn(&client, &thread_start.thread.id, "wait").await;
    wait_for_event(&mut events, &thread_start.thread.id, "turn.started").await;

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_start.thread.id.clone(),
            include_turns: false,
        },
    )
    .await;
    let read_thread = read.thread.expect("thread/read returns thread");
    assert_eq!(read_thread.status.kind, "running");
    assert_eq!(
        read_thread.status.active_turn_id.as_deref(),
        Some(started.turn_id.as_str())
    );
    assert!(read_thread.status.active_flags.is_empty());

    let listed: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: None,
            cursor: None,
        },
    )
    .await;
    let listed_thread = listed
        .data
        .iter()
        .find(|thread| thread.id == thread_start.thread.id)
        .expect("thread/list includes active thread");
    assert_eq!(listed_thread.status.kind, "running");
    assert_eq!(
        listed_thread.status.active_turn_id.as_deref(),
        Some(started.turn_id.as_str())
    );
    assert!(listed_thread.status.active_flags.is_empty());
}

#[tokio::test]
async fn thread_read_includes_partial_reasoning_while_streaming() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(ReasoningThenPendingEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-active-reasoning-read-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let thread_id = thread_start.thread.id.clone();
    let started = start_turn(&client, &thread_id, "show your work").await;
    let reasoning = wait_for_notification(
        &mut notifications,
        "item/reasoning/textDelta",
        Some(&thread_id),
    )
    .await;

    assert_eq!(reasoning.params["turnId"], started.turn_id);
    assert_eq!(reasoning.params["event"]["delta"]["delta"], "thinking");

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: true,
        },
    )
    .await;
    let thread = read.thread.expect("thread/read returns thread");
    let turn = thread
        .turns
        .expect("thread/read returns turns")
        .into_iter()
        .find(|turn| turn.id == started.turn_id)
        .expect("thread/read includes the active turn");

    let reasoning_item = turn
        .items
        .iter()
        .find_map(|item| match item {
            Item::Reasoning {
                id,
                content,
                status,
                ..
            } => Some((id, content, status)),
            _ => None,
        })
        .expect("thread/read includes partial reasoning");

    assert_eq!(
        reasoning_item.0.as_str(),
        reasoning.params["event"]["itemId"].as_str().unwrap()
    );
    assert_eq!(reasoning_item.1, &vec!["thinking".to_string()]);
    assert_eq!(reasoning_item.2, &Some(ThreadItemStatus::InProgress));
    assert!(!turn.items.iter().any(|item| matches!(
        item,
        Item::AgentMessage {
            phase: Some(phase),
            ..
        } if phase == "reasoning"
    )));

    let _: TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id,
            turn_id: Some(started.turn_id),
        },
    )
    .await;

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn item_stream_persistence_failures_emit_thread_status_flag() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(ReasoningThenPendingEngine));
    builder.thread_store_factory(Arc::new(FailingItemEventThreadStoreFactory::default()));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let thread_id = thread_start.thread.id.clone();
    let started = start_turn(&client, &thread_id, "show your work").await;

    let flagged = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let notification = notifications.recv().await.unwrap();
            if notification.method != "thread/status/changed" {
                continue;
            }
            if notification.params["threadId"] != thread_id {
                continue;
            }
            let has_failure_flag = notification.params["status"]["activeFlags"]
                .as_array()
                .is_some_and(|flags| {
                    flags
                        .iter()
                        .any(|flag| flag.as_str() == Some("itemPersistenceFailed"))
                });
            if has_failure_flag {
                break notification;
            }
        }
    })
    .await
    .expect("item stream persistence failure should emit a status notification");

    assert_eq!(flagged.params["status"]["activeTurnId"], started.turn_id);

    let _: TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id,
            turn_id: Some(started.turn_id),
        },
    )
    .await;
}
