use super::*;

#[tokio::test]
async fn workspace_create_list_and_thread_start_defaults_cwd_to_root() {
    let root = std::env::temp_dir().join(format!("roder-workspace-one-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let created: roder_protocol::WorkspaceCreateResult = request(
        &client,
        "workspace/create",
        Some(serde_json::json!({
            "name": "One Root",
            "roots": [{ "path": root.display().to_string(), "name": "api" }]
        })),
    )
    .await;
    assert_eq!(created.workspace.name, "One Root");
    assert_eq!(created.workspace.roots.len(), 1);
    assert_eq!(created.workspace.roots[0].name, "api");

    let listed: roder_protocol::WorkspaceListResult =
        request(&client, "workspace/list", Some(serde_json::json!({}))).await;
    assert!(
        listed
            .workspaces
            .iter()
            .any(|workspace| workspace.id == created.workspace.id)
    );

    let started: ThreadStartResult = request(
        &client,
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": created.workspace.id,
            "rootId": created.workspace.default_root_id,
            "ephemeral": false
        })),
    )
    .await;
    assert_eq!(
        started.cwd,
        root.canonicalize().unwrap().display().to_string()
    );
    assert_eq!(started.workspace_id, created.workspace.id);
    assert_eq!(started.root_id, created.workspace.default_root_id);
    assert_eq!(
        started.thread.workspace_id.as_deref(),
        Some(started.workspace_id.as_str())
    );
    assert_eq!(
        started.thread.root_id.as_deref(),
        Some(started.root_id.as_str())
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn workspace_files_rebuild_children_query_and_read_flow() {
    let root = workspace_files_temp_root("flow");
    std::fs::create_dir_all(root.join("roadmap")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("empty-dir")).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    std::fs::write(
        root.join("roadmap/001-desktop-custom-user-extensions.md"),
        "# Desktop Custom User Extensions\n\nbody\n",
    )
    .unwrap();
    std::fs::write(root.join("roadmap/STATUS.md"), "# Status\n").unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn lib() {}\n").unwrap();
    std::fs::write(root.join("assets/logo.png"), [0_u8, 1, 2, 3]).unwrap();
    std::fs::write(root.join("node_modules/pkg/index.js"), "ignored").unwrap();

    let mut fixture = workspace_files_fixture(root, "Files Flow").await;
    let workspace_id = fixture.workspace_id.clone();
    let root_id = fixture.root_id.clone();

    let missing: serde_json::Value = request(
        &fixture.client,
        "workspace/files/status",
        Some(serde_json::json!({ "workspaceId": workspace_id.as_str() })),
    )
    .await;
    assert_eq!(missing["status"]["state"], "missing");

    let workspace_children: serde_json::Value = request(
        &fixture.client,
        "workspace/files/children",
        Some(serde_json::json!({ "workspaceId": workspace_id.as_str() })),
    )
    .await;
    assert_eq!(workspace_children["entries"][0]["name"], "repo");
    assert_eq!(workspace_children["entries"][0]["kind"], "directory");

    let rebuild: serde_json::Value = request(
        &fixture.client,
        "workspace/files/rebuild",
        Some(serde_json::json!({ "workspaceId": workspace_id.as_str() })),
    )
    .await;
    assert_eq!(rebuild["status"]["state"], "ready");
    assert_eq!(rebuild["status"]["fileCount"], 4);

    let building = wait_for_notification(
        &mut fixture.notifications,
        "workspace/files/statusChanged",
        None,
    )
    .await;
    assert_eq!(building.params["status"]["state"], "building");
    let ready = wait_for_notification(
        &mut fixture.notifications,
        "workspace/files/statusChanged",
        None,
    )
    .await;
    assert_eq!(ready.params["status"]["state"], "ready");
    assert_eq!(ready.params["status"]["fileCount"], 4);

    let root_children: serde_json::Value = request(
        &fixture.client,
        "workspace/files/children",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str()
        })),
    )
    .await;
    let root_names = root_children["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(root_names.contains(&"roadmap"));
    assert!(root_names.contains(&"src"));
    assert!(root_names.contains(&"empty-dir"));
    assert!(!root_names.contains(&"node_modules"));

    let roadmap_children: serde_json::Value = request(
        &fixture.client,
        "workspace/files/children",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str(),
            "path": "roadmap"
        })),
    )
    .await;
    assert_eq!(roadmap_children["entries"].as_array().unwrap().len(), 2);
    assert!(
        roadmap_children["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["path"].as_str().unwrap().starts_with("roadmap/"))
    );

    let query: serde_json::Value = request(
        &fixture.client,
        "workspace/files/query",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "query": "desktop custom",
            "limit": 5
        })),
    )
    .await;
    assert_eq!(
        query["matches"][0]["entry"]["path"],
        "roadmap/001-desktop-custom-user-extensions.md"
    );
    assert_eq!(query["indexedFileCount"], 4);

    let directory_query: serde_json::Value = request(
        &fixture.client,
        "workspace/files/query",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "query": "roadmap",
            "limit": 5
        })),
    )
    .await;
    assert!(
        directory_query["matches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|match_result| {
                match_result["entry"]["path"] == "roadmap"
                    && match_result["entry"]["kind"] == "directory"
                    && match_result["entry"]["hasChildren"] == true
            })
    );

    let read: serde_json::Value = request(
        &fixture.client,
        "workspace/files/read",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str(),
            "path": "roadmap/001-desktop-custom-user-extensions.md",
            "limit": 17
        })),
    )
    .await;
    assert_eq!(read["encoding"], "utf8");
    assert_eq!(read["text"], "# Desktop Custom ");
    assert_eq!(read["entry"]["kind"], "file");
    assert_eq!(read["hasMore"], true);

    // Second page: reading from a byte offset returns the next window, not a
    // re-read from the start.
    let next_page: serde_json::Value = request(
        &fixture.client,
        "workspace/files/read",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str(),
            "path": "roadmap/001-desktop-custom-user-extensions.md",
            "offset": 17,
            "limit": 16
        })),
    )
    .await;
    assert_eq!(next_page["offset"], 17);
    assert_eq!(next_page["text"], "User Extensions\n");
    assert_eq!(next_page["hasMore"], true);

    let binary: serde_json::Value = request(
        &fixture.client,
        "workspace/files/read",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str(),
            "path": "assets/logo.png"
        })),
    )
    .await;
    assert_eq!(binary["encoding"], "binary");
    assert!(binary["text"].is_null());

    let invalid = request_error(
        &fixture.client,
        "workspace/files/read",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "rootId": root_id.as_str(),
            "path": "../secret.txt"
        })),
    )
    .await;
    assert_eq!(invalid.code, -32602);
}

#[tokio::test]
async fn workspace_files_query_emits_implicit_build_notification() {
    let root = workspace_files_temp_root("implicit");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn lib() {}\n").unwrap();

    let mut fixture = workspace_files_fixture(root, "Implicit Build").await;
    let workspace_id = fixture.workspace_id.clone();

    // No explicit rebuild: querying a never-built index must build it on demand
    // and still emit building -> ready status notifications.
    let query: serde_json::Value = request(
        &fixture.client,
        "workspace/files/query",
        Some(serde_json::json!({
            "workspaceId": workspace_id.as_str(),
            "query": "lib"
        })),
    )
    .await;
    assert_eq!(query["status"]["state"], "ready");
    assert_eq!(query["matches"][0]["entry"]["path"], "src/lib.rs");

    let building = wait_for_notification(
        &mut fixture.notifications,
        "workspace/files/statusChanged",
        None,
    )
    .await;
    assert_eq!(building.params["status"]["state"], "building");
    let ready = wait_for_notification(
        &mut fixture.notifications,
        "workspace/files/statusChanged",
        None,
    )
    .await;
    assert_eq!(ready.params["status"]["state"], "ready");
}

#[tokio::test]
async fn multi_root_workspace_threads_round_trip_root_selection() {
    let root = std::env::temp_dir().join(format!("roder-workspace-many-{}", uuid::Uuid::new_v4()));
    let frontend = root.join("frontend");
    let backend = root.join("backend");
    std::fs::create_dir_all(&frontend).unwrap();
    std::fs::create_dir_all(&backend).unwrap();
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let created: roder_protocol::WorkspaceCreateResult = request(
        &client,
        "workspace/create",
        Some(serde_json::json!({
            "name": "Full Stack",
            "roots": [
                { "path": frontend.display().to_string(), "name": "frontend" },
                { "path": backend.display().to_string(), "name": "backend" }
            ],
            "defaultRootPath": frontend.display().to_string()
        })),
    )
    .await;
    let backend_root = created
        .workspace
        .roots
        .iter()
        .find(|root| root.name == "backend")
        .unwrap();

    let started: ThreadStartResult = request(
        &client,
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": created.workspace.id,
            "rootId": backend_root.id,
            "ephemeral": false
        })),
    )
    .await;
    let read: ThreadReadResult = request(
        &client,
        "thread/read",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "includeTurns": false
        })),
    )
    .await;
    let thread = read.thread.unwrap();
    assert_eq!(
        thread.workspace_id.as_deref(),
        Some(created.workspace.id.as_str())
    );
    assert_eq!(thread.root_id.as_deref(), Some(backend_root.id.as_str()));
    assert_eq!(
        thread.cwd,
        backend.canonicalize().unwrap().display().to_string()
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn workspace_create_rejects_relative_and_missing_roots() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    for (path, expected) in [
        ("relative/project".to_string(), "absolute"),
        (
            std::env::temp_dir()
                .join(format!("missing-{}", uuid::Uuid::new_v4()))
                .display()
                .to_string(),
            "not accessible",
        ),
    ] {
        let error = request_error(
            &client,
            "workspace/create",
            Some(serde_json::json!({
                "roots": [{ "path": path }]
            })),
        )
        .await;
        assert_eq!(error.code, -32602);
        assert!(error.message.contains(expected), "{:?}", error.message);
    }
}
