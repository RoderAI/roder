use super::*;

#[tokio::test]
async fn runtime_drain_reports_lifecycle_persistence_failure() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    // This store supports normal thread and event persistence but intentionally
    // leaves extension-state persistence unsupported, exercising the drain's
    // durable-proof failure path without making the turn itself fail.
    builder.thread_store_factory(Arc::new(RecordingThreadStoreFactory::default()));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let thread = start_thread(&client).await;
    let started = start_turn(&client, &thread.thread.id, "wait for persistence failure").await;

    let drained: RuntimeDrainResult = rpc_expect_ok(
        &client,
        "runtime/drain",
        RuntimeDrainParams {
            timeout_ms: Some(1_000),
        },
    )
    .await;

    assert_eq!(drained.status, RuntimeDrainStatus::PersistenceFailed);
    assert_eq!(drained.interrupted_turn_ids, vec![started.turn_id]);
    assert!(drained.remaining_turn_ids.is_empty());

    let lifecycle_metrics: LifecycleMetricsResult =
        rpc_expect_ok(&client, "lifecycle/metrics", LifecycleMetricsParams {}).await;
    assert_eq!(lifecycle_metrics.metrics.shutdown_drain_count, 1);
    assert_eq!(lifecycle_metrics.metrics.persistence_failed_count, 1);
    assert!(
        lifecycle_metrics
            .metrics
            .lifecycle_persistence_failure_count
            >= 1,
        "the durable lifecycle append failure must be observable"
    );
}

#[tokio::test]
async fn turn_interrupt_reports_durable_lifecycle_state() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-turn-lifecycle-read-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let thread = start_thread(&client).await;
    let thread_id = thread.thread.id.clone();
    let started = start_turn(&client, &thread_id, "wait for cancellation").await;
    wait_for_notification(
        &mut notifications,
        "turn/lifecycleUpdated",
        Some(&thread_id),
    )
    .await;

    let _: TurnInterruptResult = rpc_expect_ok(
        &client,
        "turn/interrupt",
        TurnInterruptParams {
            thread_id: thread_id.clone(),
            turn_id: Some(started.turn_id.clone()),
        },
    )
    .await;

    let requested = wait_for_notification(
        &mut notifications,
        "turn/lifecycleUpdated",
        Some(&thread_id),
    )
    .await;
    assert_eq!(requested.params["lifecycle"]["turnId"], started.turn_id);
    assert_eq!(
        requested.params["lifecycle"]["state"],
        "interrupt_requested"
    );
    assert_eq!(requested.params["lifecycle"]["cleanup"], "requested");

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: false,
        },
    )
    .await;
    assert!(
        read.lifecycle
            .records
            .iter()
            .any(|record| record.turn_id == started.turn_id
                && matches!(
                    record.state,
                    roder_api::lifecycle::TurnLifecycleState::InterruptRequested
                        | roder_api::lifecycle::TurnLifecycleState::Interrupted
                ))
    );

    let completed = wait_for_notification(
        &mut notifications,
        "turn/lifecycleUpdated",
        Some(&thread_id),
    )
    .await;
    assert_eq!(completed.params["lifecycle"]["turnId"], started.turn_id);
    assert_eq!(completed.params["lifecycle"]["state"], "interrupted");
    assert_eq!(completed.params["lifecycle"]["cleanup"], "unknown");
    assert_eq!(
        completed.params["lifecycle"]["ownership"],
        "runtime_task_only"
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn repeated_turn_interrupts_emit_one_terminal_interrupted_lifecycle() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-turn-lifecycle-double-interrupt-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();

    let thread = start_thread(&client).await;
    let thread_id = thread.thread.id.clone();
    let started = start_turn(&client, &thread_id, "wait for repeated cancellation").await;
    wait_for_notification(
        &mut notifications,
        "turn/lifecycleUpdated",
        Some(&thread_id),
    )
    .await;

    let params = serde_json::to_value(TurnInterruptParams {
        thread_id: thread_id.clone(),
        turn_id: Some(started.turn_id.clone()),
    })
    .unwrap();
    let _: TurnInterruptResult = request(&client, "turn/interrupt", Some(params.clone())).await;
    let _: TurnInterruptResult = request(&client, "turn/interrupt", Some(params)).await;

    let mut requested = 0;
    let mut interrupted = 0;
    let mut completed = 0;
    tokio::time::timeout(Duration::from_secs(2), async {
        while interrupted == 0 {
            let notification = notifications.recv().await.unwrap();
            if notification.method != "turn/lifecycleUpdated"
                || notification.params["lifecycle"]["turnId"] != started.turn_id
            {
                continue;
            }
            match notification.params["lifecycle"]["state"].as_str() {
                Some("interrupt_requested") => requested += 1,
                Some("interrupted") => interrupted += 1,
                Some("completed") => completed += 1,
                _ => {}
            }
        }
    })
    .await
    .expect("interrupted lifecycle notification");
    assert_eq!(requested, 1, "repeated interrupts must be idempotent");
    assert_eq!(interrupted, 1, "exactly one terminal interrupt is expected");
    assert_eq!(completed, 0, "interrupt must not transition to completed");

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: false,
        },
    )
    .await;
    let record = read
        .lifecycle
        .records
        .iter()
        .find(|record| record.turn_id == started.turn_id)
        .expect("durable lifecycle record");
    assert_eq!(
        record.state,
        roder_api::lifecycle::TurnLifecycleState::Interrupted
    );

    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn runtime_drain_interrupts_pending_turn_and_reports_clean() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(PendingEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-runtime-drain-clean-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let thread = start_thread(&client).await;
    let thread_id = thread.thread.id.clone();
    let started = start_turn(&client, &thread_id, "wait for shutdown drain").await;

    let drained: RuntimeDrainResult = rpc_expect_ok(
        &client,
        "runtime/drain",
        RuntimeDrainParams {
            timeout_ms: Some(1_000),
        },
    )
    .await;
    assert_eq!(drained.status, RuntimeDrainStatus::Clean);
    assert_eq!(drained.interrupted_turn_ids, vec![started.turn_id.clone()]);
    assert!(drained.remaining_turn_ids.is_empty());

    let lifecycle_metrics: LifecycleMetricsResult =
        rpc_expect_ok(&client, "lifecycle/metrics", LifecycleMetricsParams {}).await;
    assert_eq!(lifecycle_metrics.metrics.shutdown_drain_count, 1);
    assert_eq!(lifecycle_metrics.metrics.clean_shutdown_count, 1);
    assert_eq!(lifecycle_metrics.metrics.deadline_exceeded_count, 0);
    assert_eq!(lifecycle_metrics.metrics.persistence_failed_count, 0);
    let serialized_metrics = serde_json::to_string(&lifecycle_metrics).unwrap();
    assert!(
        !serialized_metrics.contains(thread_id.as_str())
            && !serialized_metrics.contains(started.turn_id.as_str()),
        "lifecycle metrics must remain identifier-free"
    );

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: thread_id.clone(),
            include_turns: false,
        },
    )
    .await;
    assert!(read.lifecycle.records.iter().any(|record| {
        record.turn_id == started.turn_id
            && record.state == roder_api::lifecycle::TurnLifecycleState::Interrupted
            && record.cleanup == roder_api::lifecycle::TurnCleanupState::Unknown
            && record.ownership == roder_api::lifecycle::TurnCleanupOwnership::RuntimeTaskOnly
            && record.reason == Some(roder_api::lifecycle::TurnLifecycleReason::Shutdown)
    }));

    let error = rpc_expect_err(
        &client,
        "turn/start",
        TurnStartParams {
            thread_id,
            input: text_input("must not start while runtime is quiescing"),
            prompt: None,
            service_tier: None,
            supports_a2ui: false,
            developer_context: None,
            mcp_auth_token: None,
            model_provider: None,
            model: None,
            reasoning: None,
            policy_mode: None,
            task_ledger_required: false,
        },
    )
    .await;
    assert!(error.message.contains("quiescing"));

    let _ = std::fs::remove_dir_all(thread_root);
}
