use super::*;

#[tokio::test]
async fn protocol_contract_fs_and_command_methods_match_protocol_contract() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime.clone());
    let mut notifications = client.subscribe_notifications();

    let dir = std::env::temp_dir().join(format!("roder-fs-command-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hello.txt");
    std::fs::write(&file, b"hello fs").unwrap();

    let read_file: serde_json::Value = request(
        &client,
        "fs/readFile",
        Some(serde_json::json!({ "path": file.display().to_string() })),
    )
    .await;
    let data = base64::engine::general_purpose::STANDARD
        .decode(read_file["dataBase64"].as_str().unwrap())
        .unwrap();
    assert_eq!(data, b"hello fs");

    let read_dir: serde_json::Value = request(
        &client,
        "fs/readDirectory",
        Some(serde_json::json!({ "path": dir.display().to_string() })),
    )
    .await;
    assert!(
        read_dir["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["fileName"] == "hello.txt"
                && entry["isFile"] == true
                && entry["isDirectory"] == false)
    );

    let blocked = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("command/exec")),
            method: "command/exec".to_string(),
            params: Some(serde_json::json!({
                "command": ["sh", "-c", "printf blocked"],
                "cwd": dir.display().to_string(),
                "timeoutMs": 5000
            })),
        })
        .await;
    let blocked_error = blocked.error.expect("command/exec should be policy-gated");
    assert_eq!(blocked_error.code, -32004);
    assert_eq!(
        blocked_error.data.unwrap()["kind"],
        serde_json::json!("approval_required")
    );

    runtime
        .set_policy_mode(PolicyMode::AcceptAll, Some("test command/exec".to_string()))
        .await
        .unwrap();

    let command: serde_json::Value = request(
        &client,
        "command/exec",
        Some(serde_json::json!({
            "command": ["sh", "-c", "printf stdout; printf stderr >&2"],
            "cwd": dir.display().to_string(),
            "timeoutMs": 5000
        })),
    )
    .await;
    assert_eq!(command["exitCode"], 0);
    assert_eq!(command["stdout"], "stdout");
    assert_eq!(command["stderr"], "stderr");

    let streamed: serde_json::Value = request(
        &client,
        "command/exec",
        Some(serde_json::json!({
            "command": ["sh", "-c", "printf stream-out; printf stream-err >&2"],
            "cwd": dir.display().to_string(),
            "processId": "process-1",
            "streamStdoutStderr": true,
            "timeoutMs": 5000
        })),
    )
    .await;
    assert_eq!(streamed["exitCode"], 0);
    assert_eq!(streamed["stdout"], "");
    assert_eq!(streamed["stderr"], "");

    let stdout_delta =
        wait_for_notification(&mut notifications, "command/exec/outputDelta", None).await;
    assert_eq!(stdout_delta.params["processId"], "process-1");
    assert_eq!(stdout_delta.params["stream"], "stdout");
    let stdout = base64::engine::general_purpose::STANDARD
        .decode(stdout_delta.params["deltaBase64"].as_str().unwrap())
        .unwrap();
    assert_eq!(stdout, b"stream-out");

    let unsupported = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("command/exec/write")),
            method: "command/exec/write".to_string(),
            params: Some(serde_json::json!({ "processId": "process-1" })),
        })
        .await;
    assert_eq!(unsupported.error.unwrap().code, -32601);
}

#[tokio::test]
async fn artifacts_methods_list_read_grep_tail_delete_and_command_spill() {
    let data_dir =
        std::env::temp_dir().join(format!("roder-artifact-e2e-{}", uuid::Uuid::new_v4()));
    let thread_root = data_dir.join("threads");
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                team_data_dir: Some(data_dir.join("teams")),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    runtime
        .set_policy_mode(PolicyMode::AcceptAll, Some("test artifacts".to_string()))
        .await
        .unwrap();
    let client = start_server_with(runtime.clone());

    let dir = std::env::temp_dir().join(format!("roder-command-artifact-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let command: serde_json::Value = request(
        &client,
        "command/exec",
        Some(serde_json::json!({
            "command": ["sh", "-c", "printf 'alpha\nneedle\nomega\n'"],
            "cwd": dir.display().to_string(),
            "processId": "process-artifact-1",
            "outputBytesCap": 8,
            "timeoutMs": 5000
        })),
    )
    .await;
    assert_eq!(command["exitCode"], 0);
    assert!(
        command["stdout"]
            .as_str()
            .unwrap()
            .contains("read_artifact")
    );
    let artifact_id = command["stdoutArtifact"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(command["stdoutArtifact"]["kind"], "command_stdout");
    let artifact_path = runtime
        .context_artifacts()
        .list_artifacts(&"app-server".to_string())
        .unwrap()
        .into_iter()
        .find(|artifact| artifact.id == artifact_id)
        .expect("stdout artifact")
        .store_path;
    assert!(
        artifact_path.starts_with(
            thread_root
                .join("app-server")
                .join("artifacts")
                .join("process-artifact-1")
                .to_string_lossy()
                .as_ref()
        )
    );

    let threads_after_command_artifact: ThreadListResult =
        request(&client, "thread/list", Some(serde_json::json!({}))).await;
    assert!(
        threads_after_command_artifact
            .data
            .iter()
            .all(|thread| thread.id != "app-server")
    );

    let listed: ArtifactListResult = rpc_expect_ok(
        &client,
        "artifact/list",
        ArtifactListParams {
            thread_id: "app-server".to_string(),
            kind: Some(ContextArtifactKind::CommandStdout),
            limit: None,
        },
    )
    .await;
    assert!(
        listed
            .artifacts
            .iter()
            .any(|artifact| artifact.id == artifact_id)
    );

    let read: ArtifactReadResult = rpc_expect_ok(
        &client,
        "artifact/read",
        ArtifactReadParams {
            thread_id: "app-server".to_string(),
            artifact_id: artifact_id.clone(),
            start_line: Some(2),
            limit: Some(1),
        },
    )
    .await;
    assert!(read.page.text.contains("2: needle"));

    let grep: ArtifactGrepResult = rpc_expect_ok(
        &client,
        "artifact/grep",
        ArtifactGrepParams {
            thread_id: "app-server".to_string(),
            artifact_id: artifact_id.clone(),
            query: "needle".to_string(),
            offset: None,
            limit: None,
        },
    )
    .await;
    assert_eq!(grep.page.total_matches, 1);

    let tail: ArtifactTailResult = rpc_expect_ok(
        &client,
        "artifact/tail",
        ArtifactTailParams {
            thread_id: "app-server".to_string(),
            artifact_id: artifact_id.clone(),
            lines: Some(1),
        },
    )
    .await;
    assert!(tail.page.text.contains("3: omega"));

    let denied = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("artifact/read-denied")),
            method: "artifact/read".to_string(),
            params: Some(
                serde_json::to_value(ArtifactReadParams {
                    thread_id: "other-thread".to_string(),
                    artifact_id: artifact_id.clone(),
                    start_line: None,
                    limit: None,
                })
                .unwrap(),
            ),
        })
        .await;
    assert!(
        denied
            .error
            .unwrap()
            .message
            .contains("does not belong to thread")
    );

    let deleted: ArtifactDeleteResult = rpc_expect_ok(
        &client,
        "artifact/delete",
        ArtifactDeleteParams {
            thread_id: "app-server".to_string(),
            artifact_id,
        },
    )
    .await;
    assert!(deleted.deleted);

    request::<SettingsSetFileBackedDynamicContextResult>(
        &client,
        "settings/set_file_backed_dynamic_context",
        Some(
            serde_json::to_value(SettingsSetFileBackedDynamicContextParams { enabled: false })
                .unwrap(),
        ),
    )
    .await;
    let disabled_command: serde_json::Value = request(
        &client,
        "command/exec",
        Some(serde_json::json!({
            "command": ["sh", "-c", "printf 'alpha\nneedle\nomega\n'"],
            "cwd": dir.display().to_string(),
            "processId": "process-artifact-disabled",
            "outputBytesCap": 8,
            "timeoutMs": 5000
        })),
    )
    .await;
    assert!(disabled_command.get("stdoutArtifact").is_none());
    assert_eq!(disabled_command["stdout"], "alpha\nne");

    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data_dir);
}

#[tokio::test]
async fn workspace_changes_list_round_trips_observed_events() {
    let store: Arc<dyn ThreadStoreFactory> = Arc::new(RecordingThreadStoreFactory::default());
    let workspace =
        std::env::temp_dir().join(format!("roder-workspace-changes-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(store);
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = LocalAppClient::new(Arc::new(app_server(runtime.clone())));
    let mut notifications = client.subscribe_notifications();

    let thread_start = start_thread(&client).await;
    let now = OffsetDateTime::now_utc();
    runtime
        .emit(roder_api::events::RoderEvent::WorkspaceChangeObserved(
            roder_api::events::WorkspaceChangeObserved {
                change: WorkspaceChangeObservation {
                    id: "workspace-change-1".to_string(),
                    thread_id: thread_start.thread.id.clone(),
                    turn_id: "turn-1".to_string(),
                    tool_call_id: "tool-1".to_string(),
                    tool_name: "shell".to_string(),
                    source: WorkspaceChangeSource::VersionControlReconciled,
                    provider_id: Some("git".to_string()),
                    confidence: WorkspaceChangeConfidence::ObservedAfterTool,
                    files: vec![WorkspaceObservedFile {
                        path: "src/index.tsx".to_string(),
                        old_path: None,
                        status: WorkspaceChangeStatus::Modified,
                        additions: 3,
                        deletions: 1,
                        binary: false,
                    }],
                    created_at: now,
                },
                timestamp: now,
            },
        ))
        .await;

    let notification =
        wait_for_notification(&mut notifications, "workspace/changeObserved", None).await;
    assert_eq!(notification.params["change"]["toolName"], "shell");

    let list: WorkspaceChangesListResult = rpc_expect_ok(
        &client,
        "workspace/changes/list",
        WorkspaceChangesListParams {
            thread_id: thread_start.thread.id.clone(),
            turn_id: None,
        },
    )
    .await;
    assert_eq!(list.changes.len(), 1);
    assert_eq!(list.changes[0].files[0].path, "src/index.tsx");

    let filtered: WorkspaceChangesListResult = rpc_expect_ok(
        &client,
        "workspace/changes/list",
        WorkspaceChangesListParams {
            thread_id: thread_start.thread.id,
            turn_id: Some("turn-2".to_string()),
        },
    )
    .await;
    assert!(filtered.changes.is_empty());

    let _ = std::fs::remove_dir_all(workspace);
}
