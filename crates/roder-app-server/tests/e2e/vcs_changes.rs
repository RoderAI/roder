use super::*;

fn run_git(workspace: &std::path::Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(workspace)
        .output()
        .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
    assert!(
        output.status.success(),
        "git {args:?} failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_output(workspace: &std::path::Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(workspace)
        .output()
        .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
    assert!(
        output.status.success(),
        "git {args:?} failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[tokio::test]
async fn vcs_changes_methods_report_full_branch_delta() {
    let workspace =
        std::env::temp_dir().join(format!("roder-git-changes-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    run_git(&workspace, &["init", "-b", "master"]);
    run_git(&workspace, &["config", "user.email", "roder@example.com"]);
    run_git(&workspace, &["config", "user.name", "Roder Test"]);
    std::fs::write(workspace.join("committed.txt"), "base\n").unwrap();
    std::fs::write(workspace.join("dirty.txt"), "base\n").unwrap();
    std::fs::write(workspace.join("both.txt"), "base\n").unwrap();
    run_git(&workspace, &["add", "committed.txt"]);
    run_git(&workspace, &["add", "dirty.txt"]);
    run_git(&workspace, &["add", "both.txt"]);
    run_git(&workspace, &["commit", "-m", "base"]);
    run_git(&workspace, &["checkout", "-b", "feature"]);
    std::fs::write(workspace.join("committed.txt"), "base\nbranch\n").unwrap();
    run_git(&workspace, &["add", "committed.txt"]);
    run_git(&workspace, &["commit", "-m", "branch change"]);
    std::fs::write(workspace.join("staged.txt"), "staged\n").unwrap();
    run_git(&workspace, &["add", "staged.txt"]);
    std::fs::write(workspace.join("both.txt"), "base\nstaged\n").unwrap();
    run_git(&workspace, &["add", "both.txt"]);
    std::fs::write(workspace.join("both.txt"), "base\nstaged\nunstaged\n").unwrap();
    std::fs::write(workspace.join("dirty.txt"), "base\ndirty\n").unwrap();
    std::fs::write(workspace.join("untracked.txt"), "untracked\n").unwrap();
    std::fs::write(workspace.join("untracked.jpg"), [0xff, 0xd8, 0xff, 0x00]).unwrap();

    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let workspace_ref = create_workspace_for_path(&client, &workspace).await;

    let list: serde_json::Value = request(
        &client,
        "vcs/changes/list",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id
        })),
    )
    .await;
    assert_eq!(list["status"]["provider"]["id"], "git");
    assert_eq!(list["status"]["activeLine"]["name"], "feature");
    assert_eq!(list["status"]["base"]["refName"], "master");
    let paths = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(paths.contains(&"committed.txt"));
    assert!(paths.contains(&"both.txt"));
    assert!(paths.contains(&"staged.txt"));
    assert!(paths.contains(&"dirty.txt"));
    assert!(paths.contains(&"untracked.txt"));
    assert!(paths.contains(&"untracked.jpg"));
    assert_eq!(list["totals"]["files"], 6);
    let binary_file = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "untracked.jpg")
        .unwrap();
    assert_eq!(binary_file["binary"], true);
    assert_eq!(binary_file["areas"], serde_json::json!(["untracked"]));
    assert_eq!(binary_file["additions"], 0);

    let staged_file = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "staged.txt")
        .unwrap();
    assert_eq!(staged_file["areas"], serde_json::json!(["staged"]));
    let dirty_file = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "dirty.txt")
        .unwrap();
    assert_eq!(dirty_file["areas"], serde_json::json!(["unstaged"]));
    let both_file = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "both.txt")
        .unwrap();
    assert_eq!(
        both_file["areas"],
        serde_json::json!(["staged", "unstaged"])
    );

    let page: serde_json::Value = request(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "committed.txt",
            "offset": 0,
            "limit": 20
        })),
    )
    .await;
    assert_eq!(page["path"], "committed.txt");
    assert!(page["content"].as_str().unwrap().contains("+branch"));
    assert_eq!(page["nextOffset"], serde_json::Value::Null);

    let staged_page: serde_json::Value = request(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "both.txt",
            "area": "staged",
            "offset": 0,
            "limit": 20
        })),
    )
    .await;
    let unstaged_page: serde_json::Value = request(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "both.txt",
            "area": "unstaged",
            "offset": 0,
            "limit": 20
        })),
    )
    .await;
    let staged_content = staged_page["content"].as_str().unwrap();
    let unstaged_content = unstaged_page["content"].as_str().unwrap();
    assert!(staged_content.contains("+staged"));
    assert!(!staged_content.contains("+unstaged"));
    assert!(unstaged_content.contains("+unstaged"));
    assert!(!unstaged_content.contains("+staged"));

    let paged: serde_json::Value = request(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "committed.txt",
            "offset": 0,
            "limit": 2
        })),
    )
    .await;
    assert_eq!(paged["offset"], 0);
    assert_eq!(paged["nextOffset"], 2);
    assert!(paged["totalLines"].as_u64().unwrap() > 2);

    let binary_page: serde_json::Value = request(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "untracked.jpg",
            "offset": 0,
            "limit": 20
        })),
    )
    .await;
    assert!(
        binary_page["content"]
            .as_str()
            .unwrap()
            .contains("Binary files /dev/null and b/untracked.jpg differ")
    );
    assert_eq!(binary_page["nextOffset"], serde_json::Value::Null);

    let invalid_path = request_error(
        &client,
        "vcs/changes/read",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id,
            "path": "../outside.txt"
        })),
    )
    .await;
    assert_eq!(invalid_path.code, -32602);
    assert!(invalid_path.message.contains("inside the repository"));

    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn vcs_mutations_require_policy_approval() {
    let workspace = std::env::temp_dir().join(format!("roder-vcs-policy-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    run_git(&workspace, &["init", "-b", "master"]);
    run_git(&workspace, &["config", "user.email", "roder@example.com"]);
    run_git(&workspace, &["config", "user.name", "Roder Test"]);
    std::fs::write(workspace.join("file.txt"), "base\n").unwrap();
    run_git(&workspace, &["add", "file.txt"]);
    run_git(&workspace, &["commit", "-m", "base"]);
    std::fs::write(workspace.join("file.txt"), "base\nchanged\n").unwrap();

    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = LocalAppClient::new(Arc::new(app_server(runtime.clone())));
    let workspace_ref = create_workspace_for_path(&client, &workspace).await;
    let select_params = serde_json::to_value(roder_protocol::VcsSelectionParams {
        workspace_id: workspace_ref.workspace_id,
        root_id: Some(workspace_ref.root_id),
        provider_id: None,
        paths: vec!["file.txt".to_string()],
        granularity: roder_api::version_control::VcsSelectionGranularity::Path,
    })
    .unwrap();

    let mut notifications = client.subscribe_notifications();
    let pending_client = client.clone();
    let pending_params = select_params.clone();
    let pending_select = tokio::spawn(async move {
        request::<serde_json::Value>(&pending_client, "vcs/select", Some(pending_params)).await
    });

    let approval = wait_for_notification(
        &mut notifications,
        "thread/approvalRequested",
        Some("app-server"),
    )
    .await;
    assert_eq!(approval.params["toolName"], "vcs/select");
    assert!(git_output(&workspace, &["diff", "--cached", "--name-only"]).is_empty());

    let resolved: ThreadResolveApprovalResult = rpc_expect_ok(
        &client,
        "thread/resolve_approval",
        ThreadResolveApprovalParams {
            approval_id: approval.params["approvalId"].as_str().unwrap().to_string(),
            approved: true,
        },
    )
    .await;
    assert!(resolved.resolved);

    let selected = pending_select.await.unwrap();
    assert_eq!(selected["providerId"], "git");
    assert_eq!(
        git_output(&workspace, &["diff", "--cached", "--name-only"]).trim(),
        "file.txt"
    );

    run_git(&workspace, &["restore", "--staged", "file.txt"]);

    runtime
        .set_policy_mode(PolicyMode::AcceptAll, Some("test vcs mutation".to_string()))
        .await
        .unwrap();

    let selected: serde_json::Value = request(&client, "vcs/select", Some(select_params)).await;
    assert_eq!(selected["providerId"], "git");
    assert_eq!(
        git_output(&workspace, &["diff", "--cached", "--name-only"]).trim(),
        "file.txt"
    );

    let _ = std::fs::remove_dir_all(workspace);
}

#[tokio::test]
async fn vcs_methods_reject_unregistered_workspace_roots() {
    let root = std::env::temp_dir().join(format!("roder-vcs-scope-{}", uuid::Uuid::new_v4()));
    let workspace = root.join("workspace");
    let sibling = root.join("sibling");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    run_git(&workspace, &["init", "-b", "master"]);
    run_git(&workspace, &["config", "user.email", "roder@example.com"]);
    run_git(&workspace, &["config", "user.name", "Roder Test"]);
    std::fs::write(workspace.join("file.txt"), "base\n").unwrap();
    run_git(&workspace, &["add", "file.txt"]);
    run_git(&workspace, &["commit", "-m", "base"]);

    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let workspace_ref = create_workspace_for_path(&client, &workspace).await;

    let status: serde_json::Value = request(
        &client,
        "vcs/status",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id
        })),
    )
    .await;
    assert_eq!(status["provider"]["id"], "git");

    let error = request_error(
        &client,
        "vcs/changes/list",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": "root_unknown"
        })),
    )
    .await;
    assert_eq!(error.code, -32602);
    assert!(error.message.contains("unknown rootId"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn vcs_changes_rejects_non_vcs_workspace() {
    let workspace =
        std::env::temp_dir().join(format!("roder-git-changes-nongit-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let workspace_ref = create_workspace_for_path(&client, &workspace).await;

    let error = request_error(
        &client,
        "vcs/changes/list",
        Some(serde_json::json!({
            "workspaceId": workspace_ref.workspace_id,
            "rootId": workspace_ref.root_id
        })),
    )
    .await;
    assert_eq!(error.code, -32000);
    assert!(error.message.contains("no version-control provider"));

    let _ = std::fs::remove_dir_all(workspace);
}
