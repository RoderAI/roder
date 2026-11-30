use super::*;

#[tokio::test]
async fn registry_allows_registered_sibling_root() {
    let root = temp_root("registered-sibling-root");
    let runtime = root.join("runtime");
    let sibling = root.join("sibling");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    let registry = WorkspaceRegistry::new(root.join("workspaces.json"));

    let created = registry
        .create(
            Some(runtime.display().to_string()),
            WorkspaceCreateParams {
                name: None,
                roots: vec![WorkspaceRootInput {
                    path: sibling.display().to_string(),
                    name: None,
                }],
                default_root_path: None,
            },
        )
        .await
        .unwrap();
    let resolved = registry
        .resolve_root(
            Some(runtime.display().to_string()),
            &created.workspace.id,
            None,
        )
        .await
        .unwrap();

    assert_eq!(
        resolved.root.path,
        sibling.canonicalize().unwrap().display().to_string()
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn registry_rejects_unknown_workspace_and_root_ids() {
    let root = temp_root("unknown-workspace-root");
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let registry = WorkspaceRegistry::new(root.join("workspaces.json"));
    let created = registry
        .create(
            None,
            WorkspaceCreateParams {
                name: None,
                roots: vec![WorkspaceRootInput {
                    path: project.display().to_string(),
                    name: None,
                }],
                default_root_path: None,
            },
        )
        .await
        .unwrap();

    let unknown_workspace = registry
        .resolve_root(None, "ws_missing", None)
        .await
        .unwrap_err();
    assert_eq!(unknown_workspace.code, -32602);
    assert!(unknown_workspace.message.contains("unknown workspaceId"));

    let unknown_root = registry
        .resolve_root(None, &created.workspace.id, Some("root_missing"))
        .await
        .unwrap_err();
    assert_eq!(unknown_root.code, -32602);
    assert!(unknown_root.message.contains("unknown rootId"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn validate_cwd_defaults_to_root_and_rejects_sibling() {
    let temp = temp_root("validate-cwd");
    let workspace = temp.join("workspace");
    let child = workspace.join("child");
    let sibling = temp.join("sibling");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    let root = workspace_root(workspace.canonicalize().unwrap(), None);

    assert_eq!(validate_cwd(&root, None).unwrap(), root.path.clone());
    assert_eq!(
        validate_cwd(&root, Some(child.display().to_string())).unwrap(),
        child.canonicalize().unwrap().display().to_string()
    );
    let error = validate_cwd(&root, Some(sibling.display().to_string())).unwrap_err();
    assert_eq!(error.code, -32602);
    assert!(error.message.contains("selected root or a child path"));
    let _ = std::fs::remove_dir_all(temp);
}

#[tokio::test]
async fn concurrent_creates_preserve_all_workspaces() {
    let root = temp_root("concurrent-creates");
    let left = root.join("left");
    let right = root.join("right");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::create_dir_all(&right).unwrap();
    let registry = std::sync::Arc::new(WorkspaceRegistry::new(root.join("workspaces.json")));

    let left_registry = std::sync::Arc::clone(&registry);
    let left_path = left.display().to_string();
    let left_task = tokio::spawn(async move {
        left_registry
            .create(
                None,
                WorkspaceCreateParams {
                    name: Some("left".to_string()),
                    roots: vec![WorkspaceRootInput {
                        path: left_path,
                        name: None,
                    }],
                    default_root_path: None,
                },
            )
            .await
            .unwrap();
    });
    let right_registry = std::sync::Arc::clone(&registry);
    let right_path = right.display().to_string();
    let right_task = tokio::spawn(async move {
        right_registry
            .create(
                None,
                WorkspaceCreateParams {
                    name: Some("right".to_string()),
                    roots: vec![WorkspaceRootInput {
                        path: right_path,
                        name: None,
                    }],
                    default_root_path: None,
                },
            )
            .await
            .unwrap();
    });

    left_task.await.unwrap();
    right_task.await.unwrap();
    let listed = registry.list(None).await.unwrap();
    assert_eq!(listed.workspaces.len(), 2);
    let names = listed
        .workspaces
        .iter()
        .map(|workspace| workspace.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names, ["left", "right"].into_iter().collect());
    let _ = std::fs::remove_dir_all(root);
}

fn temp_root(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "roder-workspaces-{prefix}-{}",
        uuid::Uuid::new_v4()
    ))
}
