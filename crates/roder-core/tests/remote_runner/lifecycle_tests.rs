use super::*;

#[tokio::test]
async fn runner_bound_text_only_turn_does_not_provision_session() {
    let session_dir = temp_dir("remote-runner-sessions");
    let workspace = temp_dir("remote-runner-workspace");
    let runtime = runtime(session_dir.clone(), workspace.clone()).await;
    let mut events = runtime.subscribe_events();
    let metadata = runtime
        .create_thread_with(unix_runner_thread_request(&workspace))
        .await
        .unwrap();
    assert!(metadata.runner_destination.is_some());
    assert!(metadata.runner_state.is_none());

    start_and_wait(&runtime, &mut events, &metadata.thread_id, "text only").await;
    let state = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state;

    assert!(state.is_none());

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn stale_remote_runner_state_falls_back_to_fresh_session() {
    let session_dir = temp_dir("remote-runner-stale-sessions");
    let workspace = temp_dir("remote-runner-stale-workspace");
    let runtime = runtime(session_dir.clone(), workspace.clone()).await;
    let metadata = runtime
        .create_thread_with(unix_runner_thread_request(&workspace))
        .await
        .unwrap();
    let destination_id = metadata
        .runner_binding
        .as_ref()
        .unwrap()
        .destination
        .id
        .clone();
    let store = JsonlThreadStore {
        base_path: session_dir.clone(),
    };
    let mut stale = metadata;
    stale.runner_state = Some(RunnerSessionState {
        provider_id: "unix-local".to_string(),
        session_id: "stale-session".to_string(),
        destination_id: destination_id.clone(),
        snapshot: None,
        metadata: serde_json::json!({ "root": "/definitely/missing/runner/root" }),
    });
    stale.updated_at = OffsetDateTime::now_utc();
    store.update_thread_metadata(stale.clone()).await.unwrap();

    let error = runtime
        .pause_thread_runner(&stale.thread_id)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("does not support pausing"));
    let recovered = runtime
        .load_thread(&stale.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state
        .unwrap();

    assert_ne!(recovered.session_id, "stale-session");
    assert_eq!(recovered.destination_id, destination_id);

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn mock_runner_e2e_tools_command_port_snapshot_resume_and_continue() {
    let session_dir = temp_dir("remote-runner-e2e-sessions");
    let workspace = temp_dir("remote-runner-e2e-workspace");
    let provider = MockRunnerProvider::default();
    *provider.state.default_workspace.lock().unwrap() = Some("/sandbox/workspace".to_string());
    let engine = Arc::new(ToolScriptEngine {
        requests: Mutex::new(0),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir.clone(),
    }));
    builder.remote_runner_provider(Arc::new(provider.clone()));
    builder.tool_contributor(Arc::new(MockRunnerToolContributor {
        state: provider.state.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                reasoning: None,
                auto_compact_token_limit: None,
                file_backed_dynamic_context: true,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                model_edit_tools: std::collections::HashMap::new(),
                model_parallel_tool_calls: std::collections::HashMap::new(),
                model_profiles: std::collections::HashMap::new(),
                tool_allowlist: Vec::new(),
                command_shell: roder_api::command_shell::default_command_shell(),
                workspace: Some(workspace.display().to_string()),
                policy_mode: roder_api::policy_mode::PolicyMode::AcceptAll,
                runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
                speed_policy: Default::default(),
                dynamic_workflows: Default::default(),
                reliability: Default::default(),
                turn_deadline_seconds: None,
                remote_runner_destination: Some(RunnerDestination {
                    id: "mock-hosted".to_string(),
                    provider_id: "mock-hosted".to_string(),
                    config: serde_json::Value::Null,
                    default_manifest: RunnerManifest::default(),
                }),
                team_data_dir: None,
                roadmap_data_dir: None,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut events = runtime.subscribe_events();
    let metadata = runtime.create_thread(None).await.unwrap();

    start_and_wait(&runtime, &mut events, &metadata.thread_id, "write and read").await;
    assert_eq!(
        provider
            .state
            .files
            .lock()
            .unwrap()
            .get("out.txt")
            .cloned()
            .unwrap(),
        b"hello from runner".to_vec()
    );

    let runner_state = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state
        .unwrap();
    let resumed = provider.resume_session(runner_state).await.unwrap();
    let command = resumed
        .run_command(RunnerCommandRequest {
            command_id: "cmd-1".to_string(),
            program: "echo".to_string(),
            args: vec!["ok".to_string()],
            cwd: None,
            env: Vec::new(),
            timeout_ms: None,
        })
        .await
        .unwrap();
    assert_eq!(command.stdout, "command ok\n");
    assert_eq!(
        resumed
            .expose_port(RunnerPortRequest {
                port: 3000,
                label: Some("web".to_string())
            })
            .await
            .unwrap()
            .url
            .as_deref(),
        Some("https://mock.runner/3000")
    );
    assert!(resumed.snapshot().await.unwrap().is_some());

    start_and_wait(&runtime, &mut events, &metadata.thread_id, "continue").await;
    assert_eq!(*provider.state.created.lock().unwrap(), 1);
    assert_eq!(
        *provider.state.resumed.lock().unwrap(),
        1,
        "the live runtime session is cached; only the explicit test resume should reattach"
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn runtime_destination_auto_binds_new_thread_when_provider_has_default_workspace() {
    let session_dir = temp_dir("remote-runner-autobind-sessions");
    let workspace = temp_dir("remote-runner-autobind-workspace");
    let provider = MockRunnerProvider::default();
    // Provider advertises a default workspace -> a runtime-level destination
    // (as set by the TUI runner picker / config default) should auto-bind.
    *provider.state.default_workspace.lock().unwrap() = Some("/runner/workspace".to_string());
    let engine = Arc::new(ToolScriptEngine {
        requests: Mutex::new(0),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir.clone(),
    }));
    builder.remote_runner_provider(Arc::new(provider.clone()));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                reasoning: None,
                auto_compact_token_limit: None,
                file_backed_dynamic_context: true,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                model_edit_tools: std::collections::HashMap::new(),
                model_parallel_tool_calls: std::collections::HashMap::new(),
                model_profiles: std::collections::HashMap::new(),
                tool_allowlist: Vec::new(),
                command_shell: roder_api::command_shell::default_command_shell(),
                workspace: Some(workspace.display().to_string()),
                policy_mode: roder_api::policy_mode::PolicyMode::AcceptAll,
                runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
                speed_policy: Default::default(),
                dynamic_workflows: Default::default(),
                reliability: Default::default(),
                turn_deadline_seconds: None,
                remote_runner_destination: Some(RunnerDestination {
                    id: "mock-hosted".to_string(),
                    provider_id: "mock-hosted".to_string(),
                    config: serde_json::Value::Null,
                    default_manifest: RunnerManifest::default(),
                }),
                team_data_dir: None,
                roadmap_data_dir: None,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );

    let metadata = runtime.create_thread(None).await.unwrap();
    let binding = metadata
        .runner_binding
        .expect("runtime-level destination should auto-bind a new thread");
    assert_eq!(binding.destination.provider_id, "mock-hosted");
    assert_eq!(
        binding.workspace,
        std::path::PathBuf::from("/runner/workspace")
    );

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn runner_pause_resume_detach_and_rejoin_reuse_one_session() {
    let session_dir = temp_dir("remote-runner-lifecycle-sessions");
    let workspace = temp_dir("remote-runner-lifecycle-workspace");
    let provider = MockRunnerProvider::default();
    let engine = Arc::new(ToolScriptEngine {
        requests: Mutex::new(0),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir.clone(),
    }));
    builder.remote_runner_provider(Arc::new(provider.clone()));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                reasoning: None,
                auto_compact_token_limit: None,
                file_backed_dynamic_context: true,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                model_edit_tools: std::collections::HashMap::new(),
                model_parallel_tool_calls: std::collections::HashMap::new(),
                model_profiles: std::collections::HashMap::new(),
                tool_allowlist: Vec::new(),
                command_shell: roder_api::command_shell::default_command_shell(),
                workspace: Some(workspace.display().to_string()),
                policy_mode: roder_api::policy_mode::PolicyMode::AcceptAll,
                runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
                speed_policy: Default::default(),
                dynamic_workflows: Default::default(),
                reliability: Default::default(),
                turn_deadline_seconds: None,
                remote_runner_destination: Some(RunnerDestination {
                    id: "mock-hosted".to_string(),
                    provider_id: "mock-hosted".to_string(),
                    config: serde_json::Value::Null,
                    default_manifest: RunnerManifest::default(),
                }),
                team_data_dir: None,
                roadmap_data_dir: None,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let metadata = runtime.create_thread(None).await.unwrap();
    let thread_id = metadata.thread_id.clone();

    // Pause establishes (creates) the session, then marks standby intent.
    let paused = runtime.pause_thread_runner(&thread_id).await.unwrap();
    assert_eq!(paused.metadata["paused"].as_bool(), Some(true));
    assert_eq!(*provider.state.created.lock().unwrap(), 1);

    // Resume wakes the (resumed) session.
    let resumed = runtime.resume_thread_runner(&thread_id).await.unwrap();
    assert_eq!(resumed.metadata["paused"].as_bool(), Some(false));

    // Detach persists durable, rejoinable state without deleting the sandbox.
    let detached = runtime.detach_thread_runner(&thread_id).await.unwrap();
    assert_eq!(detached.provider_id, "mock-hosted");
    let persisted = runtime
        .load_thread(&thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state
        .unwrap();
    assert_eq!(persisted.session_id, detached.session_id);

    // Rejoin (simulating a fresh process) reuses the same sandbox via the
    // persisted state and never provisions a new one.
    let rejoined = runtime
        .rejoin_thread_runner(&thread_id, None)
        .await
        .unwrap();
    assert_eq!(rejoined.session_id, detached.session_id);
    assert_eq!(
        *provider.state.created.lock().unwrap(),
        1,
        "rejoin must not create a new sandbox"
    );
    assert_eq!(*provider.state.resumed.lock().unwrap(), 1);

    // Rejoin refreshes the live cache; a subsequent lifecycle operation uses
    // that handle instead of asking the provider to reattach again.
    runtime.resume_thread_runner(&thread_id).await.unwrap();
    assert_eq!(*provider.state.resumed.lock().unwrap(), 1);

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
#[ignore]
async fn live_sprites_runner_runtime_creates_session_and_offloads_operations() {
    if std::env::var(SPRITES_LIVE_ENV).ok().as_deref() != Some("1") {
        eprintln!("set {SPRITES_LIVE_ENV}=1 to run the live Sprites runtime smoke");
        return;
    }

    let session_dir = temp_dir("remote-runner-sprites-live-sessions");
    let workspace = temp_dir("remote-runner-sprites-live-workspace");
    let provider = Arc::new(SpritesRunnerProvider::default());
    let engine = Arc::new(FinalEngine {
        requests: Mutex::new(0),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir.clone(),
    }));
    builder.remote_runner_provider(provider.clone());
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                reasoning: None,
                auto_compact_token_limit: None,
                file_backed_dynamic_context: true,
                hosted_web_search: HostedWebSearchConfig::disabled(),
                model_edit_tools: std::collections::HashMap::new(),
                model_parallel_tool_calls: std::collections::HashMap::new(),
                model_profiles: std::collections::HashMap::new(),
                tool_allowlist: Vec::new(),
                command_shell: roder_api::command_shell::default_command_shell(),
                workspace: Some(workspace.display().to_string()),
                policy_mode: roder_api::policy_mode::PolicyMode::AcceptAll,
                runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
                speed_policy: Default::default(),
                dynamic_workflows: Default::default(),
                reliability: Default::default(),
                turn_deadline_seconds: None,
                remote_runner_destination: Some(RunnerDestination {
                    id: "sprites-live-runtime".to_string(),
                    provider_id: SPRITES_PROVIDER_ID.to_string(),
                    config: serde_json::json!({
                        "sprite_name_prefix": "roder-core-live",
                        "cleanup": "delete-on-close",
                        "working_dir": "/home/sprite/roder-core-live"
                    }),
                    default_manifest: RunnerManifest::default(),
                }),
                team_data_dir: None,
                roadmap_data_dir: None,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut events = runtime.subscribe_events();
    let metadata = runtime.create_thread(None).await.unwrap();

    start_and_wait(
        &runtime,
        &mut events,
        &metadata.thread_id,
        "create live sprites runner session",
    )
    .await;
    let runner_state = runtime
        .load_thread(&metadata.thread_id)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap()
        .runner_state
        .unwrap();
    assert_eq!(runner_state.provider_id, SPRITES_PROVIDER_ID);
    assert_eq!(runner_state.destination_id, "sprites-live-runtime");

    let session = provider.resume_session(runner_state).await.unwrap();
    let command = session
        .run_command(RunnerCommandRequest {
            command_id: "live-runtime-python".to_string(),
            program: "python3".to_string(),
            args: vec!["-c".to_string(), "print(2+2)".to_string()],
            cwd: None,
            env: Vec::new(),
            timeout_ms: None,
        })
        .await
        .unwrap();
    assert_eq!(command.exit_code, Some(0));
    assert_eq!(command.stdout.trim(), "4");
    session
        .write_file(RunnerFileWriteRequest {
            path: "runtime-proof.txt".into(),
            contents: b"hello from roder runtime\n".to_vec(),
        })
        .await
        .unwrap();
    let read = session
        .read_file(RunnerFileReadRequest {
            path: "runtime-proof.txt".into(),
        })
        .await
        .unwrap();
    assert_eq!(read.contents, b"hello from roder runtime\n");
    assert!(session.snapshot().await.unwrap().is_some());
    session.close().await.unwrap();

    let _ = std::fs::remove_dir_all(session_dir);
    let _ = std::fs::remove_dir_all(workspace);
}
