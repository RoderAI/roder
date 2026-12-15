use std::time::Duration;

use roder_api::lifecycle::{TurnCleanupState, TurnLifecycleRecord, TurnLifecycleState};
use roder_api::policy_mode::PolicyMode;
use roder_api::thread::ThreadStore;
use roder_core::StartTurnRequest;
use roder_ext_jsonl_thread_store::store::JsonlThreadStore;
use roder_protocol::{ThreadBranchResult, ThreadReadResult, WorkspaceCreateResult};
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::{client_with_home, request, request_error, start_parent_thread};

#[tokio::test(flavor = "multi_thread")]
async fn saved_thread_actions_persist_and_branch_in_place_without_a_checkout() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let client = client_with_home(home.path());
    let parent = start_parent_thread(&client, project.path()).await;
    let _: Value = request(
        &client,
        "turn/start",
        json!({
            "threadId": parent, "input":[{"type":"text","text":"hello from parent"}]
        }),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let saved: ThreadReadResult =
                request(&client, "thread/read", json!({"threadId": parent})).await;
            if saved.thread.unwrap().status.kind == "idle"
                && saved
                    .lifecycle
                    .records
                    .iter()
                    .any(|record| record.state == TurnLifecycleState::Completed)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    let _: Value = request(
        &client,
        "thread/rename",
        json!({"threadId":parent, "name":"  Parent  "}),
    )
    .await;
    client
        .app_server()
        .runtime
        .set_thread_policy_mode(&parent, PolicyMode::AcceptAll)
        .await
        .unwrap();
    let copy: ThreadBranchResult =
        request(&client, "thread/branch", json!({"threadId":parent})).await;
    assert_eq!(
        copy.thread.cwd,
        project.path().canonicalize().unwrap().display().to_string()
    );
    assert!(copy.thread.workspace_fork.is_none());
    assert_eq!(copy.thread.parent_thread_id.as_ref(), Some(&parent));
    let child = copy.thread.id;
    let target: WorkspaceCreateResult = request(
        &client,
        "workspace/create",
        json!({"roots":[{"path": destination.path()}]}),
    )
    .await;
    let _: Value = request(&client, "thread/move", json!({
        "threadId":child, "workspaceId":target.workspace.id, "rootId":target.workspace.default_root_id
    })).await;
    // Simulate a turn that resolved the old workspace before the move was admitted.
    let stale = StartTurnRequest {
        thread_id: child.clone(),
        message: "stale".into(),
        workspace: copy.thread.cwd,
        images: vec![],
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        instructions: Default::default(),
        developer_context: None,
        task_ledger_required: false,
        service_tier_override: None,
    };
    let error = client
        .app_server()
        .runtime
        .start_turn(stale)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("workspace changed"));
    drop(client);

    let client = client_with_home(home.path());
    assert_eq!(
        client
            .app_server()
            .runtime
            .thread_policy_mode(&child)
            .await
            .unwrap(),
        Some(PolicyMode::AcceptAll)
    );
    let saved: ThreadReadResult = request(&client, "thread/read", json!({"threadId":parent})).await;
    assert_eq!(saved.thread.unwrap().name.as_deref(), Some("Parent"));
    let moved: ThreadReadResult = request(
        &client,
        "thread/read",
        json!({"threadId":child, "includeTurns":true}),
    )
    .await;
    let moved = moved.thread.unwrap();
    assert_eq!(
        moved.cwd,
        destination
            .path()
            .canonicalize()
            .unwrap()
            .display()
            .to_string()
    );
    assert_eq!(moved.workspace_id.as_ref(), Some(&target.workspace.id));
    assert_eq!(
        moved.root_id.as_ref(),
        Some(&target.workspace.default_root_id)
    );
    let turns = moved.turns.unwrap();
    assert_eq!(turns.len(), 1);
    assert!(turns[0].items.len() >= 2);
    assert!(
        serde_json::to_string(&turns)
            .unwrap()
            .contains("hello from parent")
    );

    let deleted: Value = request(&client, "thread/delete", json!({"threadId":child})).await;
    assert_eq!(deleted["deleted"], true);
    request_error(
        &client,
        "thread/goal/set",
        json!({"threadId":child, "objective":"late write"}),
    )
    .await;
    assert!(!home.path().join("threads").join(&child).exists());
    let archived: Value = request(&client, "thread/archive", json!({"threadId":parent})).await;
    assert_eq!(archived["archived"], true);
    assert!(
        home.path()
            .join("archived_threads")
            .join(&parent)
            .join("metadata.json")
            .exists()
    );
    for id in [child, parent] {
        let missing: ThreadReadResult =
            request(&client, "thread/read", json!({"threadId":id})).await;
        assert!(missing.thread.is_none());
    }
}

#[tokio::test]
async fn rejects_unsafe_or_in_flight_thread_actions() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let client = client_with_home(home.path());
    let id = start_parent_thread(&client, project.path()).await;
    let store = JsonlThreadStore {
        base_path: home.path().join("threads"),
    };
    let metadata = store.load_thread_metadata(&id).await.unwrap().unwrap();
    let workspace = metadata.workspace_id.unwrap();
    request_error(
        &client,
        "thread/move",
        json!({"threadId":id,"workspaceId":"unknown"}),
    )
    .await;
    request_error(&client, "thread/rename", json!({"threadId":id,"name":" "})).await;
    let running = TurnLifecycleRecord::new(
        id.clone(),
        "turn".into(),
        TurnLifecycleState::Running,
        TurnCleanupState::NotRequested,
        None,
        OffsetDateTime::now_utc(),
    );
    store
        .append_extension_state(&id, &running.extension_state().unwrap())
        .await
        .unwrap();
    for (method, mut params) in [
        ("thread/archive", json!({})),
        ("thread/delete", json!({})),
        ("thread/branch", json!({})),
        ("thread/rename", json!({"name":"Test"})),
        ("thread/move", json!({"workspaceId":workspace})),
    ] {
        params["threadId"] = json!("../threads");
        assert!(
            request_error(&client, method, params.clone())
                .await
                .contains("invalid saved thread")
        );
        params["threadId"] = json!(id);
        assert!(
            request_error(&client, method, params)
                .await
                .contains("still running")
        );
    }
    assert!(store.load_thread_metadata(&id).await.unwrap().is_some());
}
