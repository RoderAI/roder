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
                include_agents: true,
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
        r#"
workflow.define({{
  name: "{name}",
  description: "E2E workflow fixture",
  hostApiVersion: 1,
  argumentsSchema: {{ type: "object" }},
  phases: ["run"],
  limits: {{ maxConcurrentAgents: 1, maxAgentsPerRun: 1 }}
}}, async (ctx) => {{
  ctx.phase.start("run");
  const topic = ctx.run.arguments.topic || "fixture child";
  const result = await ctx.agents.run("worker", {{
    lane: "scout",
    description: "run " + topic,
    prompt: "Run " + topic,
    output: "fixture-output:" + topic
  }});
  return ctx.report.markdown(result.output);
}});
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
async fn workflows_methods_plan_approve_control_save_and_deny() {
    let repo = std::env::temp_dir().join(format!(
        "roder-workflows-app-server-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&repo).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(repo.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(
        Runtime::new(
            registry,
            RuntimeConfig {
                workspace: Some(repo.display().to_string()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let plan: WorkflowsPlanResult = rpc_expect_ok(
        &client,
        "workflows/plan",
        WorkflowsPlanParams {
            thread_id: Some("thread-workflow".to_string()),
            turn_id: Some("turn-workflow".to_string()),
            prompt: "run fixture workflow".to_string(),
            workspace: Some(repo.display().to_string()),
            arguments: serde_json::json!({ "topic": "Task 6 argument propagation" }),
            script: Some(workflow_script_fixture("e2e-workflow")),
        },
    )
    .await;
    assert!(plan.approval_required);
    assert_eq!(
        plan.run.status,
        roder_api::dynamic_workflows::WorkflowRunStatus::AwaitingApproval
    );
    let approved: WorkflowsApproveResult = rpc_expect_ok(
        &client,
        "workflows/approve",
        WorkflowsApproveParams {
            run_id: plan.run.run_id.clone(),
            decision: WorkflowApprovalDecision::RunOnce,
            reason: Some("test approval".to_string()),
        },
    )
    .await;
    assert_eq!(
        approved.approval.decision,
        WorkflowApprovalDecision::RunOnce
    );
    let paused: WorkflowsPauseResult = rpc_expect_ok(
        &client,
        "workflows/pause",
        WorkflowsPauseParams {
            run_id: plan.run.run_id.clone(),
            cancel_running_agents: false,
            reason: Some("test pause".to_string()),
        },
    )
    .await;
    assert_eq!(
        paused.run.status,
        roder_api::dynamic_workflows::WorkflowRunStatus::Paused
    );
    let resumed: WorkflowsResumeResult = rpc_expect_ok(
        &client,
        "workflows/resume",
        WorkflowsResumeParams {
            run_id: plan.run.run_id.clone(),
        },
    )
    .await;
    assert_eq!(
        resumed.run.status,
        roder_api::dynamic_workflows::WorkflowRunStatus::Running
    );
    let completed = wait_for_workflow_status(
        &client,
        &plan.run.run_id,
        roder_api::dynamic_workflows::WorkflowRunStatus::Completed,
    )
    .await;
    assert_eq!(completed.agents.len(), 1);
    assert!(
        completed.agents[0]
            .description
            .contains("Task 6 argument propagation")
    );
    let listed: WorkflowsListResult = rpc_expect_ok(
        &client,
        "workflows/list",
        WorkflowsListParams {
            thread_id: None,
            include_terminal: true,
        },
    )
    .await;
    assert!(listed.runs.iter().any(|run| run.run_id == plan.run.run_id));
    let saved: WorkflowsSaveResult = rpc_expect_ok(
        &client,
        "workflows/save",
        WorkflowsSaveParams {
            run_id: plan.run.run_id.clone(),
            name: "e2e-workflow".to_string(),
            scope: WorkflowsSaveScope::Workspace,
            overwrite: true,
        },
    )
    .await;
    assert!(
        saved
            .script
            .source
            .path
            .as_deref()
            .unwrap()
            .ends_with(".workflow.js")
    );
    let scripts: WorkflowsScriptsListResult = rpc_expect_ok(
        &client,
        "workflows/scripts/list",
        WorkflowsScriptsListParams {
            workspace: Some(repo.display().to_string()),
            include_user: false,
            include_builtin: false,
        },
    )
    .await;
    assert!(
        scripts
            .scripts
            .iter()
            .any(|script| script.name == "e2e-workflow")
    );
    let stop_plan: WorkflowsPlanResult = rpc_expect_ok(
        &client,
        "workflows/plan",
        WorkflowsPlanParams {
            thread_id: None,
            turn_id: None,
            prompt: "stop fixture workflow".to_string(),
            workspace: Some(repo.display().to_string()),
            arguments: serde_json::json!({}),
            script: Some(workflow_script_fixture("stoppable-workflow")),
        },
    )
    .await;
    let _: WorkflowsApproveResult = rpc_expect_ok(
        &client,
        "workflows/approve",
        WorkflowsApproveParams {
            run_id: stop_plan.run.run_id.clone(),
            decision: WorkflowApprovalDecision::RunOnce,
            reason: None,
        },
    )
    .await;
    let stopped: WorkflowsStopResult = rpc_expect_ok(
        &client,
        "workflows/stop",
        WorkflowsStopParams {
            run_id: stop_plan.run.run_id,
            reason: Some("test stop".to_string()),
        },
    )
    .await;
    assert_eq!(
        stopped.run.status,
        roder_api::dynamic_workflows::WorkflowRunStatus::Stopped
    );
    let deny_plan: WorkflowsPlanResult = rpc_expect_ok(
        &client,
        "workflows/plan",
        WorkflowsPlanParams {
            thread_id: None,
            turn_id: None,
            prompt: "deny fixture workflow".to_string(),
            workspace: Some(repo.display().to_string()),
            arguments: serde_json::json!({}),
            script: Some(workflow_script_fixture("denied-workflow")),
        },
    )
    .await;
    let denied: WorkflowsApproveResult = rpc_expect_ok(
        &client,
        "workflows/approve",
        WorkflowsApproveParams {
            run_id: deny_plan.run.run_id,
            decision: WorkflowApprovalDecision::Deny,
            reason: Some("not now".to_string()),
        },
    )
    .await;
    assert_eq!(denied.approval.decision, WorkflowApprovalDecision::Deny);
    assert_eq!(
        denied.run.status,
        roder_api::dynamic_workflows::WorkflowRunStatus::Failed
    );
    let notification_methods = wait_for_workflow_notification_methods(
        &mut notifications,
        &[
            "workflows/approvalRequested",
            "workflows/started",
            "workflows/agentCompleted",
            "workflows/completed",
            "workflows/paused",
            "workflows/resumed",
            "workflows/stopped",
            "workflows/denied",
        ],
    )
    .await;
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/approvalRequested")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/started")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/agentCompleted")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/completed")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/paused")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/resumed")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/stopped")
    );
    assert!(
        notification_methods
            .iter()
            .any(|method| method == "workflows/denied")
    );
}
