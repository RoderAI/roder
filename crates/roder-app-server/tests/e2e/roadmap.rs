use super::*;

fn roadmap_fixture() -> &'static str {
    "# Roadmapping Mode Implementation Plan\n\n**Goal:** Add roadmapping mode.\n**Architecture:** Roadmap documents are first-class state.\n**Tech Stack:** Rust.\n\n## Owned Paths\n\n- Modify: `crates/roder-app-server/src/server.rs`\n\n## Tasks\n\n- [ ] Add app-server tests\n- [ ] Wire roadmap methods\n\nRun:\n\n```sh\ncargo test -p roder-app-server --test e2e roadmap_methods\n```\n\nAcceptance:\n- App-server roadmap behavior is covered.\n\n## Phase Acceptance\n\n- [ ] App-server works.\n"
}

#[tokio::test]
async fn roadmap_methods_update_documents_threads_and_notifications() {
    let root =
        std::env::temp_dir().join(format!("roder-roadmap-app-server-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("roadmap")).unwrap();
    std::fs::write(
        root.join("roadmap/20-roadmapping-mode.md"),
        roadmap_fixture(),
    )
    .unwrap();

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(root.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let server = Arc::new(app_server(runtime));
    let client = LocalAppClient::new(server.clone());
    let mut notifications = client.subscribe_notifications();

    let listed: serde_json::Value = request(&client, "roadmap/list", None).await;
    assert_eq!(listed["documents"].as_array().unwrap().len(), 1);

    let read: serde_json::Value = request(
        &client,
        "roadmap/read",
        Some(serde_json::json!({ "path": "roadmap/20-roadmapping-mode.md" })),
    )
    .await;
    assert_eq!(
        read["document"]["title"],
        "Roadmapping Mode Implementation Plan"
    );
    let task_id = read["document"]["tasks"][0]["id"].as_str().unwrap();

    let created: serde_json::Value = request(
        &client,
        "roadmap/create",
        Some(serde_json::json!({
            "slug": "new-plan",
            "title": "New Plan",
            "goal": "Create a new plan."
        })),
    )
    .await;
    assert_eq!(
        created["path"].as_str().unwrap().replace('\\', "/"),
        "roadmap/21-new-plan.md"
    );

    let patched: serde_json::Value = request(
        &client,
        "roadmap/patch",
        Some(serde_json::json!({
            "path": "roadmap/21-new-plan.md",
            "oldText": "Create a new plan.",
            "newText": "Create a patched plan."
        })),
    )
    .await;
    assert_eq!(patched["changed"], true);

    let updated: serde_json::Value = request(
        &client,
        "roadmap/task/update",
        Some(serde_json::json!({
            "path": "roadmap/20-roadmapping-mode.md",
            "taskId": task_id,
            "checked": true,
            "evidence": "app-server test evidence"
        })),
    )
    .await;
    assert_eq!(updated["checked"], true);

    let opened: serde_json::Value = request(
        &client,
        "thread/roadmap/open",
        Some(serde_json::json!({ "path": "roadmap/20-roadmapping-mode.md" })),
    )
    .await;
    assert_eq!(
        opened["document"]["path"],
        root.join("roadmap/20-roadmapping-mode.md")
            .display()
            .to_string()
    );

    let spawned: serde_json::Value = request(
        &client,
        "roadmap/thread/spawn",
        Some(serde_json::json!({
            "path": "roadmap/20-roadmapping-mode.md",
            "taskId": task_id
        })),
    )
    .await;
    assert!(
        !spawned["thread"]["thread_id"]
            .as_str()
            .unwrap()
            .trim()
            .is_empty()
    );
    let spawned_thread_id = spawned["thread"]["thread_id"].as_str().unwrap();
    let spawned_thread: serde_json::Value = request(
        &client,
        "thread/read",
        Some(serde_json::json!({
            "threadId": spawned_thread_id,
            "includeTurns": true
        })),
    )
    .await;
    assert_eq!(spawned_thread["thread"]["id"], spawned_thread_id);

    let attached: serde_json::Value = request(
        &client,
        "thread/attach",
        Some(serde_json::json!({
            "path": "roadmap/20-roadmapping-mode.md",
            "taskId": task_id,
            "threadId": "thread-existing",
            "title": "Existing worker"
        })),
    )
    .await;
    assert_eq!(attached["thread"]["thread_id"], "thread-existing");

    let threads: serde_json::Value = request(
        &client,
        "roadmap/thread/list",
        Some(serde_json::json!({ "path": "roadmap/20-roadmapping-mode.md" })),
    )
    .await;
    assert!(threads["threads"].as_array().unwrap().len() >= 2);

    let validation: serde_json::Value = request(
        &client,
        "roadmap/validate",
        Some(serde_json::json!({ "path": "roadmap/20-roadmapping-mode.md" })),
    )
    .await;
    assert!(
        validation["results"][0]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let mut methods = Vec::new();
    for _ in 0..8 {
        let notification = tokio::time::timeout(Duration::from_secs(2), notifications.recv())
            .await
            .unwrap()
            .unwrap();
        methods.push(notification.method);
        if methods
            .iter()
            .any(|method| method == "roadmap/threadChanged")
        {
            break;
        }
    }
    assert!(methods.iter().any(|method| method == "roadmap/changed"));
    assert!(methods.iter().any(|method| method == "roadmap/taskChanged"));
    assert!(
        methods
            .iter()
            .any(|method| method == "roadmap/threadChanged")
    );

    let unsupported = request_error(
        &client,
        "acp/roadmap/open",
        Some(serde_json::json!({ "path": "roadmap/20-roadmapping-mode.md" })),
    )
    .await;
    assert_eq!(unsupported.code, -32601);
}
