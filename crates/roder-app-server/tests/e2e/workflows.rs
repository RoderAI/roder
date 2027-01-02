use super::*;

async fn wait_for_workflow_status(
    client: &LocalAppClient,
    run_id: &str,
    status: roder_api::dynamic_workflows::WorkflowRunStatus,
) -> roder_api::dynamic_workflows::WorkflowRun {
    for _ in 0..100 {
        let result: WorkflowsGetResult = rpc_expect_ok(
            client,
            "workflows/get",
            WorkflowsGetParams {
                run_id: run_id.to_string(),
                include_script_body: false,
            },
        )
        .await;
        if result.run.status == status {
            return result.run;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("workflow {run_id} did not reach {status:?}");
}

fn workflow_script_fixture(name: &str) -> String {
    format!(
        r#"/**
 * ---
 * name: {name}
 * description: E2E workflow fixture
 * phase: Run -- One agent answers
 * ---
 */
export default async function fixture(args) {{
  const first = await host.agent(`Say hello to ${{args.query}}`, {{ label: "Run/hello", readonly: true }}).wait();
  return `${{first.status}}: ${{first.text}}`;
}}
"#
    )
}

async fn wait_for_workflow_notification_methods(
    notifications: &mut tokio::sync::broadcast::Receiver<roder_protocol::JsonRpcNotification>,
    expected: &[&str],
) -> Vec<String> {
    let mut methods = Vec::new();
    for _ in 0..100 {
        while let Ok(notification) = notifications.try_recv() {
            if notification.method.starts_with("workflows/") {
                methods.push(notification.method);
            }
        }
        if expected
            .iter()
            .all(|expected| methods.iter().any(|method| method == expected))
        {
            return methods;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    methods
}

#[tokio::test]
async fn workflow_import_methods_scan_preview_and_enable_passive_items() {
    let repo = std::env::temp_dir().join(format!(
        "roder-workflow-app-server-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(repo.join(".agents/skills/demo")).unwrap();
    std::fs::write(repo.join("AGENTS.md"), "Use the repo AGENTS instructions.").unwrap();
    std::fs::write(
        repo.join(".agents/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Demo skill\n---\nBody",
    )
    .unwrap();
    let state_path = repo.join("roder-home").join("workflow-imports.json");
    unsafe {
        std::env::set_var("RODER_WORKFLOW_IMPORTS_PATH", &state_path);
    }

    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(repo.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let scan: WorkflowScanResult = rpc_expect_ok(
        &client,
        "workflow/scan",
        WorkflowScanParams {
            workspace: Some(repo.display().to_string()),
            include_user: false,
        },
    )
    .await;
    assert!(scan.scan.errors.is_empty());
    let guidance = scan
        .scan
        .items
        .iter()
        .find(|item| item.title == "AGENTS.md")
        .unwrap();
    assert!(!guidance.approval_required);

    let preview: WorkflowPreviewResult = rpc_expect_ok(
        &client,
        "workflow/preview",
        WorkflowPreviewParams {
            workspace: Some(repo.display().to_string()),
            item_id: Some(guidance.id.clone()),
        },
    )
    .await;
    assert_eq!(preview.items.len(), 1);

    let enabled: WorkflowEnableResult = rpc_expect_ok(
        &client,
        "workflow/enable",
        WorkflowEnableParams {
            workspace: Some(repo.display().to_string()),
            item_id: guidance.id.clone(),
            approve_side_effects: false,
        },
    )
    .await;
    assert_eq!(enabled.item.id, guidance.id);
    assert!(state_path.exists());
}

#[tokio::test]
async fn workflows_methods_start_approve_run_save_and_deny() {
    use roder_api::dynamic_workflows::WorkflowRunStatus;

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(repo.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let mut config = RuntimeConfig {
        workspace: Some(repo.display().to_string()),
        ..RuntimeConfig::default()
    };
    config.dynamic_workflows.data_dir = Some(dir.path().join("data"));
    let client = start_server_with(Arc::new(Runtime::new(registry, config).unwrap()));
    let mut notifications = client.subscribe_notifications();
    let start = |name: &str| WorkflowsStartParams {
        script: Some(workflow_script_fixture(name)),
        arguments: "the crew".into(),
        ..Default::default()
    };

    let check: WorkflowsCheckResult = rpc_expect_ok(
        &client,
        "workflows/check",
        WorkflowsCheckParams {
            script: Some(workflow_script_fixture("checked")),
            arguments: "the crew".into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(check.agents, 1);

    let started: WorkflowsStartResult =
        rpc_expect_ok(&client, "workflows/start", start("e2e-workflow")).await;
    assert!(started.approval_required);
    assert_eq!(started.run.status, WorkflowRunStatus::AwaitingApproval);
    let run_id = started.run.run_id;
    let approved: WorkflowsApproveResult = rpc_expect_ok(
        &client,
        "workflows/approve",
        WorkflowsApproveParams {
            run_id: run_id.clone(),
            decision: WorkflowApprovalDecision::RunOnce,
            reason: None,
        },
    )
    .await;
    assert_eq!(approved.run.status, WorkflowRunStatus::Running);
    let completed = wait_for_workflow_status(&client, &run_id, WorkflowRunStatus::Completed).await;
    // The fixture model's own words, from a real child conversation.
    let report = completed.report.unwrap();
    assert!(report.starts_with("completed: "), "{report}");
    assert!(report.len() > "completed: ".len(), "{report}");
    assert!(completed.agents[0].thread_id.is_some());
    assert_eq!(completed.script.body, None);

    let list = |include_ended| WorkflowsListParams {
        include_ended,
        ..Default::default()
    };
    let listed: WorkflowsListResult = rpc_expect_ok(&client, "workflows/list", list(true)).await;
    assert_eq!(listed.runs[0].run_id, run_id);
    let listed: WorkflowsListResult = rpc_expect_ok(&client, "workflows/list", list(false)).await;
    assert!(listed.runs.is_empty());

    let saved: WorkflowsSaveResult = rpc_expect_ok(
        &client,
        "workflows/save",
        WorkflowsSaveParams {
            run_id,
            scope: WorkflowsSaveScope::Workspace,
            overwrite: false,
        },
    )
    .await;
    assert!(saved.path.ends_with(".agents/workflows/e2e-workflow.js"));
    let expanded: CommandsExpandResult = rpc_expect_ok(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "e2e-workflow".to_string(),
            arguments: "x".to_string(),
            workspace: None,
        },
    )
    .await;
    assert!(
        expanded.command.workflow,
        "a saved workflow is a command at once"
    );

    let named = WorkflowsStartParams {
        name: Some("e2e-workflow".to_string()),
        arguments: "x".into(),
        ..Default::default()
    };
    let started: WorkflowsStartResult = rpc_expect_ok(&client, "workflows/start", named).await;
    let denied: WorkflowsApproveResult = rpc_expect_ok(
        &client,
        "workflows/approve",
        WorkflowsApproveParams {
            run_id: started.run.run_id,
            decision: WorkflowApprovalDecision::Deny,
            reason: Some("not now".to_string()),
        },
    )
    .await;
    assert_eq!(denied.run.status, WorkflowRunStatus::Stopped);

    let expected = [
        "workflows/approvalRequested",
        "workflows/approved",
        "workflows/started",
        "workflows/phaseStarted",
        "workflows/agentStarted",
        "workflows/agentCompleted",
        "workflows/completed",
        "workflows/denied",
    ];
    let methods = wait_for_workflow_notification_methods(&mut notifications, &expected).await;
    for method in expected {
        assert!(
            methods.iter().any(|seen| seen == method),
            "missing {method}"
        );
    }
}
