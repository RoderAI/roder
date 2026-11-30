use super::*;

#[tokio::test]
async fn protocol_contract_methods_support_protocol_startup_contract() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    let initialize: serde_json::Value =
        request(&client, "initialize", Some(serde_json::json!({}))).await;
    assert_eq!(initialize["provider"], PROVIDER_MOCK);

    let models: serde_json::Value =
        request(&client, "model/list", Some(serde_json::json!({}))).await;
    assert!(
        models["models"]
            .as_array()
            .is_some_and(|models| !models.is_empty())
    );

    let list: serde_json::Value = request(
        &client,
        "thread/list",
        Some(serde_json::json!({ "limit": 100 })),
    )
    .await;
    assert!(list["data"].as_array().is_some());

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

    let read: serde_json::Value = request(
        &client,
        "thread/read",
        Some(serde_json::json!({
            "threadId": thread_id,
            "includeTurns": true
        })),
    )
    .await;
    assert_eq!(read["thread"]["id"], started["thread"]["id"]);
}

#[tokio::test]
async fn thread_list_supports_newest_first_cursor_pages() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    for _ in 0..3 {
        let _: serde_json::Value = request(
            &client,
            "thread/start",
            Some(serde_json::json!({
                "model": "mock",
                "modelProvider": PROVIDER_MOCK,
                "workspaceId": workspace.workspace_id,
                "rootId": workspace.root_id,
                "cwd": "/tmp",
                "ephemeral": false,
            })),
        )
        .await;
    }

    let first: serde_json::Value = request(
        &client,
        "thread/list",
        Some(serde_json::json!({ "limit": 2 })),
    )
    .await;
    assert_eq!(first["data"].as_array().unwrap().len(), 2);
    let cursor = first["nextCursor"].as_str().expect("next cursor");
    let first_ids = first["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|thread| thread["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();

    let second: serde_json::Value = request(
        &client,
        "thread/list",
        Some(serde_json::json!({ "limit": 2, "cursor": cursor })),
    )
    .await;
    assert_eq!(second["data"].as_array().unwrap().len(), 1);
    assert!(second["nextCursor"].is_null());
    assert!(second["backwardsCursor"].as_str().is_some());
    let second_id = second["data"][0]["id"].as_str().unwrap();
    assert!(!first_ids.iter().any(|id| id == second_id));
}

#[tokio::test]
async fn thread_start_rejects_missing_workspace_or_escaping_cwd() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let workspace = create_workspace_for_path(&client, std::path::Path::new("/tmp")).await;

    for (params, expected) in [
        (
            serde_json::json!({
                "model": "mock",
                "modelProvider": PROVIDER_MOCK,
                "ephemeral": false,
            }),
            "workspaceId",
        ),
        (
            serde_json::json!({
                "model": "mock",
                "modelProvider": PROVIDER_MOCK,
                "workspaceId": workspace.workspace_id.clone(),
                "rootId": workspace.root_id.clone(),
                "cwd": "/",
                "ephemeral": false,
            }),
            "cwd",
        ),
        // An explicit empty allowlist would silently fail open to the full toolset.
        (
            serde_json::json!({
                "model": "mock",
                "modelProvider": PROVIDER_MOCK,
                "workspaceId": workspace.workspace_id.clone(),
                "rootId": workspace.root_id.clone(),
                "toolAllowlist": [],
                "ephemeral": false,
            }),
            "toolAllowlist",
        ),
    ] {
        let response = client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/start")),
                method: "thread/start".to_string(),
                params: Some(params),
            })
            .await;

        let error = response.error.expect("thread/start should reject params");
        assert_eq!(error.code, -32602);
        assert!(
            error.message.contains(expected),
            "unexpected error message: {}",
            error.message
        );
    }
}

#[tokio::test]
async fn thread_start_persists_tool_allowlist_and_developer_instructions() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(RecordingThreadStoreFactory::default()));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let cwd = test_cwd();
    let workspace = create_workspace_for_path(&client, std::path::Path::new(&cwd)).await;
    let started: ThreadStartResult = rpc_expect_ok(
        &client,
        "thread/start",
        ThreadStartParams {
            selection: None,
            model: None,
            model_provider: None,
            reasoning: None,
            workspace_id: workspace.workspace_id,
            root_id: Some(workspace.root_id),
            cwd: Some(cwd),
            tool_allowlist: Some(vec!["edit".to_string(), "read_file".to_string()]),
            service_tier: None,
            developer_instructions: Some("You are embedded in a host app.".to_string()),
            external_tools: None,
            mcp_auth_token: None,
            runner: None,
            ephemeral: false,
        },
    )
    .await;

    assert_eq!(started.thread.tool_allowlist, vec!["edit", "read_file"]);
    assert_eq!(
        started.thread.developer_instructions.as_deref(),
        Some("You are embedded in a host app.")
    );

    let read: ThreadReadResult = rpc_expect_ok(
        &client,
        "thread/read",
        ThreadReadParams {
            thread_id: started.thread.id.clone(),
            include_turns: false,
        },
    )
    .await;
    let thread = read.thread.expect("thread/read returns thread");
    assert_eq!(thread.tool_allowlist, vec!["edit", "read_file"]);
    assert_eq!(
        thread.developer_instructions.as_deref(),
        Some("You are embedded in a host app.")
    );
}

#[tokio::test]
async fn thread_archive_removes_thread_from_protocol_thread_list() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(RecordingThreadStoreFactory::default()));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let started = start_thread(&client).await;

    let archived: ThreadArchiveResult = rpc_expect_ok(
        &client,
        "thread/archive",
        ThreadArchiveParams {
            thread_id: started.thread.id.clone(),
        },
    )
    .await;

    assert!(archived.archived);
    assert_eq!(archived.thread_id, started.thread.id);

    let threads: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: None,
            cursor: None,
        },
    )
    .await;
    assert!(
        !threads
            .data
            .iter()
            .any(|thread| thread.id == archived.thread_id)
    );
}
