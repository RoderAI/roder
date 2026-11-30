use super::*;

#[tokio::test]
async fn runner_session_is_reused_by_workspace_tools_on_later_turns() {
    let session_dir = temp_dir("runner-reuse-sessions");
    let scratch = temp_dir("runner-reuse-scratch");
    let provider = MockRunnerProvider::default();
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![
            tool_call_round(&[(
                "write",
                "write_file",
                r#"{"path":"reuse.txt","content":"same session"}"#,
            )]),
            final_round(),
            tool_call_round(&[("read", "read_file", r#"{"path":"reuse.txt"}"#)]),
        ],
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();

    run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;
    let second = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    assert_eq!(*provider.state.created.lock().unwrap(), 1);
    assert_eq!(*provider.state.resumed.lock().unwrap(), 0);
    let read = second
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("read_file"))
        .unwrap();
    assert!(read.output.as_deref().unwrap().contains("same session"));

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn failed_runner_initialization_is_retryable_without_local_fallback() {
    let session_dir = temp_dir("runner-retry-sessions");
    let scratch = temp_dir("runner-retry-scratch");
    let provider = MockRunnerProvider::default();
    std::fs::write(scratch.join("retry-a.txt"), "host-only sentinel a").unwrap();
    std::fs::write(scratch.join("retry-b.txt"), "host-only sentinel b").unwrap();
    *provider.state.create_failures_remaining.lock().unwrap() = 1;
    // Long enough that the second read reaches the runner while the first
    // is still creating it, even on a loaded machine; at 25ms the second read
    // could arrive after the failure and start its own retry.
    provider.state.create_delay_ms.store(500, Ordering::SeqCst);
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![
            // Independent reads are eligible for concurrent initialization.
            // Writes intentionally serialize under the exclusive default.
            tool_call_round(&[
                ("first-read-a", "read_file", r#"{"path":"retry-a.txt"}"#),
                ("first-read-b", "read_file", r#"{"path":"retry-b.txt"}"#),
            ]),
            final_round(),
            tool_call_round(&[(
                "second-write",
                "write_file",
                r#"{"path":"retry.txt","content":"remote only"}"#,
            )]),
        ],
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();

    let first = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;
    assert_eq!(first.len(), 2);
    assert!(
        first.iter().all(|call| call.is_error),
        "expected every concurrent caller to share the initialization error: {first:?}"
    );
    assert_eq!(*provider.state.created.lock().unwrap(), 1);
    assert!(first.iter().all(|call| {
        call.output.as_deref().is_some_and(|text| {
            text.contains("mock runner creation failed") && !text.contains("host-only sentinel")
        })
    }));
    let first_state = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state;
    assert!(first_state.is_none());

    let second = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;
    assert!(second.iter().all(|call| !call.is_error));
    assert_eq!(*provider.state.created.lock().unwrap(), 2);
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("retry.txt")
            .cloned(),
        Some(b"remote only".to_vec())
    );
    assert!(
        !scratch.join("retry.txt").exists(),
        "retry must not write locally"
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn interrupted_turn_does_not_strand_runner_initialization() {
    let session_dir = temp_dir("runner-interrupt-sessions");
    let scratch = temp_dir("runner-interrupt-scratch");
    let provider = MockRunnerProvider::default();
    *provider.state.create_failures_remaining.lock().unwrap() = 1;
    provider.state.create_delay_ms.store(100, Ordering::SeqCst);
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "interrupted-write",
            "write_file",
            r#"{"path":"never-written.txt","content":"interrupted"}"#,
        )])],
    );
    let metadata = runtime
        .create_thread_with(mock_runner_thread_request(&scratch))
        .await
        .unwrap();
    let create_started = provider.state.create_started.notified();

    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: metadata.thread_id.clone(),
            message: "begin a runner-backed write".to_string(),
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
    tokio::time::timeout(Duration::from_secs(1), create_started)
        .await
        .expect("runner initialization should start");
    runtime
        .interrupt_turn(metadata.thread_id.clone(), turn_id)
        .await
        .unwrap();

    // The detached singleflight finishes the failed attempt after the turn is
    // gone. A later caller observes that failure and can then retry instead of
    // waiting forever on an `Initializing` slot owned by the aborted turn.
    let state = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match runtime.pause_thread_runner(&metadata.thread_id).await {
                Ok(state) => break state,
                Err(error) if error.to_string().contains("mock runner creation failed") => {
                    tokio::task::yield_now().await;
                }
                Err(error) => panic!("unexpected runner retry error: {error:#}"),
            }
        }
    })
    .await
    .expect("runner initialization should recover after interrupt");

    assert_eq!(state.session_id, "mock-session");
    assert_eq!(*provider.state.created.lock().unwrap(), 2);
    assert!(!scratch.join("never-written.txt").exists());
    assert!(
        runtime
            .load_thread(&metadata.thread_id)
            .await
            .unwrap()
            .unwrap()
            .metadata
            .unwrap()
            .runner_state
            .is_some()
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn runner_bound_thread_routes_coding_tools_through_remote_runner() {
    let session_dir = temp_dir("runner-bound-sessions");
    let scratch = temp_dir("runner-bound-scratch");
    let provider = MockRunnerProvider::default();
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![
            tool_call_round(&[
                (
                    "write",
                    "write_file",
                    r#"{"path":"remote-out.txt","content":"hello from runner"}"#,
                ),
                ("shell", "shell", r#"{"command":"echo hi"}"#),
                ("exec", "exec_command", r#"{"cmd":"echo nope"}"#),
            ]),
            tool_call_round(&[("read", "read_file", r#"{"path":"remote-out.txt"}"#)]),
        ],
    );

    let metadata = runtime
        .create_thread_with(roder_core::CreateThreadRequest {
            title: None,
            workspace: scratch.display().to_string(),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: Some(roder_core::ThreadRunnerSelection {
                provider_id: "mock-hosted".to_string(),
                config: serde_json::json!({ "space_id": "space-1" }),
                workspace: "/sandbox/workspace".to_string(),
                read_roots: Vec::new(),
            }),
        })
        .await
        .unwrap();
    let binding = metadata.runner_binding.clone().expect("runner binding");
    assert_eq!(binding.destination.provider_id, "mock-hosted");
    assert_eq!(
        binding.destination.id,
        format!("thread-{}", metadata.thread_id)
    );
    assert_eq!(binding.destination.config["space_id"], "space-1");
    assert_eq!(binding.workspace, PathBuf::from("/sandbox/workspace"));

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;

    // write_file went to the runner, not local disk.
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("remote-out.txt")
            .cloned(),
        Some(b"hello from runner".to_vec())
    );
    assert!(!scratch.join("remote-out.txt").exists());

    // shell executed through the runner session, scoped to the runner workspace root.
    let shell_command = provider
        .state
        .commands
        .lock()
        .unwrap()
        .iter()
        .find(|command| command.args.contains(&"echo hi".to_string()))
        .cloned()
        .expect("shell command routed to runner");
    assert_eq!(shell_command.program, "sh");
    assert_eq!(
        shell_command.cwd.as_deref(),
        Some(std::path::Path::new("/sandbox/workspace"))
    );

    // read_file returned the runner contents.
    let read = completed
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("read_file"))
        .expect("read_file completed");
    assert!(!read.is_error);
    assert!(
        read.output
            .as_deref()
            .unwrap_or_default()
            .contains("hello from runner")
    );

    // Codex-shaped exec_command is a completed one-shot runner command.
    let exec = completed
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("exec_command"))
        .expect("exec_command completed");
    assert!(!exec.is_error);
    assert!(
        exec.output
            .as_deref()
            .unwrap_or_default()
            .contains("Status: completed"),
        "unexpected exec output: {:?}",
        exec.output
    );
    assert_eq!(*provider.state.created.lock().unwrap(), 1);
    let runner_state = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state;
    assert!(runner_state.is_some());

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn unbound_thread_keeps_local_coding_tools_on_a_runner_capable_server() {
    let session_dir = temp_dir("runner-unbound-sessions");
    let scratch = temp_dir("runner-unbound-scratch");
    let provider = MockRunnerProvider::default();
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "write",
            "write_file",
            r#"{"path":"local-out.txt","content":"hello locally"}"#,
        )])],
    );

    let metadata = runtime.create_thread(None).await.unwrap();
    assert!(metadata.runner_binding.is_none());

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;
    let write = completed
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("write_file"))
        .expect("write_file completed");
    assert!(!write.is_error);

    assert_eq!(
        std::fs::read_to_string(scratch.join("local-out.txt")).unwrap(),
        "hello locally"
    );
    assert!(provider.state.files.lock().unwrap().is_empty());
    assert_eq!(*provider.state.created.lock().unwrap(), 0);

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn unbound_thread_cannot_touch_host_when_local_workspaces_are_disabled() {
    let session_dir = temp_dir("runner-hosted-unbound-sessions");
    let scratch = temp_dir("runner-hosted-unbound-scratch");
    let provider = MockRunnerProvider::default();
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        provider.clone(),
        vec![tool_call_round(&[(
            "write",
            "write_file",
            r#"{"path":"must-not-touch-host.txt","content":"host escape"}"#,
        )])],
    );
    runtime.set_allow_local_workspaces(false);
    let host_path = scratch.join("must-not-touch-host.txt");
    std::fs::write(&host_path, "original host contents").unwrap();
    let mut events = runtime.subscribe_events();

    let metadata = runtime.create_thread(None).await.unwrap();
    assert!(metadata.runner_binding.is_none());

    let completed = run_turn_collecting_tool_calls(&runtime, &metadata.thread_id, &scratch).await;
    let write = completed
        .iter()
        .find(|call| call.tool_name.as_deref() == Some("write_file"))
        .expect("write_file completed with an isolation error");
    assert!(write.is_error);
    assert!(
        write
            .output
            .as_deref()
            .unwrap_or_default()
            .contains("local workspace execution is disabled")
    );
    assert_eq!(
        std::fs::read_to_string(&host_path).unwrap(),
        "original host contents"
    );
    let mut preview_emitted = false;
    while let Ok(envelope) = events.try_recv() {
        if matches!(envelope.event, RoderEvent::FileChangePreviewReady(_)) {
            preview_emitted = true;
        }
    }
    assert!(
        !preview_emitted,
        "hosted calls must not read a host preview"
    );
    assert!(provider.state.files.lock().unwrap().is_empty());
    assert_eq!(*provider.state.created.lock().unwrap(), 0);

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}

#[tokio::test]
async fn thread_runner_binding_rejects_unknown_providers_and_relative_workspaces() {
    let session_dir = temp_dir("runner-validate-sessions");
    let scratch = temp_dir("runner-validate-scratch");
    let runtime = coding_tools_runtime(
        session_dir.clone(),
        scratch.clone(),
        MockRunnerProvider::default(),
        Vec::new(),
    );

    let request = |provider_id: &str, workspace: &str| roder_core::CreateThreadRequest {
        title: None,
        workspace: scratch.display().to_string(),
        workspace_id: None,
        root_id: None,
        provider: None,
        model: None,
        selection_mode: None,
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner: Some(roder_core::ThreadRunnerSelection {
            provider_id: provider_id.to_string(),
            config: serde_json::json!({}),
            workspace: workspace.to_string(),
            read_roots: Vec::new(),
        }),
    };

    let unknown = runtime
        .create_thread_with(request("missing-provider", "/sandbox/workspace"))
        .await
        .unwrap_err();
    assert!(unknown.to_string().contains("is not installed"));

    let relative = runtime
        .create_thread_with(request("mock-hosted", "sandbox/workspace"))
        .await
        .unwrap_err();
    assert!(relative.to_string().contains("absolute"));

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(scratch);
}
