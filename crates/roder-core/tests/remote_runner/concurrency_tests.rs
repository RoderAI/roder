use super::*;

#[tokio::test]
async fn runner_bound_mcp_only_turn_does_not_provision_session() {
    let session_dir = temp_dir("runner-mcp-only-sessions");
    let scratch = temp_dir("runner-mcp-only-scratch");
    let provider = MockRunnerProvider::default();
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "mcp-list",
            "mcp__vex__repositories",
            r#"{"organization":"vex"}"#,
        )])],
    );
    let mut request = mock_runner_thread_request(&scratch);
    request.external_tools = vec![ToolSpec {
        name: "mcp__vex__repositories".to_string(),
        description: "List repositories through Vex MCP".to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "organization": { "type": "string" } },
            "additionalProperties": false
        }),
    }];
    let metadata = runtime.create_thread_with(request).await.unwrap();

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    assert!(completed.iter().all(|call| !call.is_error));
    assert_eq!(*provider.state.created.lock().unwrap(), 0);
    let persisted = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state;
    assert!(persisted.is_none());

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn concurrent_first_workspace_tools_initialize_one_runner_session() {
    let session_dir = temp_dir("runner-singleflight-sessions");
    let scratch = temp_dir("runner-singleflight-scratch");
    let provider = MockRunnerProvider::default();
    provider.state.create_delay_ms.store(25, Ordering::SeqCst);
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[
            ("write-a", "write_file", r#"{"path":"a.txt","content":"a"}"#),
            ("write-b", "write_file", r#"{"path":"b.txt","content":"b"}"#),
        ])],
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    assert!(completed.iter().all(|call| !call.is_error));
    assert_eq!(*provider.state.created.lock().unwrap(), 1);
    let persisted = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state;
    assert!(persisted.is_some());

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn runner_tool_timeout_uses_deadline_remaining_after_lazy_provisioning() {
    let session_dir = temp_dir("runner-deadline-sessions");
    let scratch = temp_dir("runner-deadline-scratch");
    let provider = MockRunnerProvider::default();
    provider
        .state
        .create_delay_ms
        .store(2_100, Ordering::SeqCst);
    let runtime = coding_tools_runtime_with_deadline(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "deadline-exec",
            "exec_command",
            r#"{"cmd":"true"}"#,
        )])],
        Some(34),
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    assert!(completed.iter().all(|call| !call.is_error));
    let commands = provider.state.commands.lock().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(
        commands[0].timeout_ms,
        Some(1_000),
        "the command lease must exclude time spent provisioning the runner"
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn runner_tool_timeout_uses_deadline_remaining_after_workspace_lease_wait() {
    let session_dir = temp_dir("runner-lease-deadline-sessions");
    let scratch = temp_dir("runner-lease-deadline-scratch");
    let provider = MockRunnerProvider::default();
    provider
        .state
        .workspace_leases_enabled
        .store(true, Ordering::SeqCst);
    provider
        .state
        .workspace_lease_acquire_delay_ms
        .store(2_100, Ordering::SeqCst);
    let runtime = coding_tools_runtime_with_deadline(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "lease-deadline-exec",
            "exec_command",
            r#"{"cmd":"true"}"#,
        )])],
        Some(34),
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    assert!(completed.iter().all(|call| !call.is_error));
    let commands = provider.state.commands.lock().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(
        commands[0].timeout_ms,
        Some(1_000),
        "the command lease must exclude time spent waiting for the workspace fence"
    );
    let lease_requests = provider.state.workspace_lease_requests.lock().unwrap();
    assert_eq!(lease_requests.len(), 1);
    assert!(lease_requests[0].acquire_timeout_ms > 0);
    assert!(lease_requests[0].lease_timeout_ms.is_some());
    assert_eq!(
        provider
            .state
            .workspace_lease_releases
            .load(Ordering::SeqCst),
        1
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn shared_runner_tool_calls_are_serialized_across_threads() {
    let session_dir = temp_dir("runner-tool-serialization-sessions");
    let scratch = temp_dir("runner-tool-serialization-scratch");
    let provider = MockRunnerProvider::default();
    provider
        .state
        .files
        .lock()
        .unwrap()
        .insert("shared.txt".to_string(), b"alpha beta\n".to_vec());
    provider
        .state
        .synchronize_reads
        .store(true, Ordering::SeqCst);
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![
            tool_call_round(&[(
                "edit-alpha",
                "edit",
                r#"{"path":"shared.txt","old_string":"alpha","new_string":"ALPHA"}"#,
            )]),
            tool_call_round(&[(
                "edit-beta",
                "edit",
                r#"{"path":"shared.txt","old_string":"beta","new_string":"BETA"}"#,
            )]),
            final_round(),
            final_round(),
        ],
    );
    let first = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();
    let second = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();
    let mut events = runtime.subscribe_events();

    for thread_id in [&first.thread_id, &second.thread_id] {
        runtime
            .start_turn(StartTurnRequest {
                thread_id: thread_id.clone(),
                message: "edit the shared runner workspace".to_string(),
                images: Vec::new(),
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                workspace: scratch.display().to_string(),
                instructions: default_instructions(),
                developer_context: None,
                task_ledger_required: false,
                service_tier_override: None,
            })
            .await
            .unwrap();
    }

    let target_threads = HashMap::from([
        (first.thread_id.clone(), false),
        (second.thread_id.clone(), false),
    ]);
    let mut completed_threads = target_threads;
    while completed_threads.values().any(|completed| !completed) {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event.event {
            RoderEvent::TurnCompleted(completed) => {
                if let Some(done) = completed_threads.get_mut(&completed.thread_id) {
                    *done = true;
                }
            }
            RoderEvent::TurnFailed(failed) if completed_threads.contains_key(&failed.thread_id) => {
                panic!("turn failed: {}", failed.error)
            }
            _ => {}
        }
    }

    assert_eq!(*provider.state.created.lock().unwrap(), 2);
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("shared.txt")
            .cloned(),
        Some(b"ALPHA BETA\n".to_vec())
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn provider_workspace_lease_serializes_shared_session_across_runtimes() {
    let first_session_dir = temp_dir("runner-cross-runtime-first-sessions");
    let second_session_dir = temp_dir("runner-cross-runtime-second-sessions");
    let first_scratch = temp_dir("runner-cross-runtime-first-scratch");
    let second_scratch = temp_dir("runner-cross-runtime-second-scratch");
    let provider = MockRunnerProvider::default();
    provider
        .state
        .workspace_leases_enabled
        .store(true, Ordering::SeqCst);
    provider
        .state
        .files
        .lock()
        .unwrap()
        .insert("shared.txt".to_string(), b"alpha beta\n".to_vec());
    provider
        .state
        .synchronize_reads
        .store(true, Ordering::SeqCst);
    let first_runtime = coding_tools_runtime(
        first_session_dir.clone(),
        first_scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "edit-alpha",
            "edit",
            r#"{"path":"shared.txt","old_string":"alpha","new_string":"ALPHA"}"#,
        )])],
    );
    let second_runtime = coding_tools_runtime(
        second_session_dir.clone(),
        second_scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "edit-beta",
            "edit",
            r#"{"path":"shared.txt","old_string":"beta","new_string":"BETA"}"#,
        )])],
    );
    let first = first_runtime
        .create_thread_with(mock_runner_thread_request(&first_scratch))
        .await
        .unwrap();
    let second = second_runtime
        .create_thread_with(mock_runner_thread_request(&second_scratch))
        .await
        .unwrap();

    let (first_completed, second_completed) = tokio::join!(
        run_turn_collecting_tool_calls(&first_runtime, &first.thread_id, &first_scratch),
        run_turn_collecting_tool_calls(&second_runtime, &second.thread_id, &second_scratch),
    );

    assert!(first_completed.iter().all(|call| !call.is_error));
    assert!(second_completed.iter().all(|call| !call.is_error));
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("shared.txt")
            .cloned(),
        Some(b"ALPHA BETA\n".to_vec())
    );
    assert_eq!(
        provider
            .state
            .workspace_lease_acquisitions
            .load(Ordering::SeqCst),
        2
    );
    assert_eq!(
        provider
            .state
            .workspace_lease_releases
            .load(Ordering::SeqCst),
        2
    );

    let _ = std::fs::remove_dir_all(first_session_dir);
    let _ = std::fs::remove_dir_all(second_session_dir);
    let _ = std::fs::remove_dir_all(first_scratch);
    let _ = std::fs::remove_dir_all(second_scratch);
}

#[tokio::test]
async fn lost_provider_workspace_lease_cancels_tool_before_its_write() {
    let session_dir = temp_dir("runner-lost-lease-sessions");
    let scratch = temp_dir("runner-lost-lease-scratch");
    let provider = MockRunnerProvider::default();
    provider
        .state
        .workspace_leases_enabled
        .store(true, Ordering::SeqCst);
    provider
        .state
        .synchronize_reads
        .store(true, Ordering::SeqCst);
    provider
        .state
        .files
        .lock()
        .unwrap()
        .insert("shared.txt".to_string(), b"alpha\n".to_vec());
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "edit-alpha",
            "edit",
            r#"{"path":"shared.txt","old_string":"alpha","new_string":"ALPHA"}"#,
        )])],
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();
    let runtime_for_turn = runtime.clone();
    let thread_id = metadata.thread_id.clone();
    let scratch_for_turn = scratch.clone();
    let turn = tokio::spawn(async move {
        run_turn_collecting_tool_calls(&runtime_for_turn, &thread_id, &scratch_for_turn).await
    });

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let started = provider.state.first_read_started.notified();
            if provider.state.reads_started.load(Ordering::SeqCst) > 0 {
                break;
            }
            started.await;
        }
    })
    .await
    .expect("the edit should begin its read while holding the provider lease");
    provider
        .state
        .workspace_lease_lost
        .store(true, Ordering::SeqCst);
    provider.state.workspace_lease_lost_notify.notify_waiters();

    let completed = turn.await.unwrap();
    let edit = completed
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("edit"))
        .expect("the lost-lease edit should produce a tool result");
    assert!(edit.is_error);
    assert!(edit.output.as_deref().unwrap().contains("lease was lost"));
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("shared.txt")
            .cloned(),
        Some(b"alpha\n".to_vec())
    );
    assert_eq!(
        provider
            .state
            .workspace_lease_releases
            .load(Ordering::SeqCst),
        1
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}
