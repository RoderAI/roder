use std::sync::Arc;

use roder_app_server::{AppServer, LocalAppClient};
use roder_protocol::{
    JsonRpcRequest, WorkflowEnableParams, WorkflowEnableResult, WorkflowPreviewParams,
    WorkflowPreviewResult, WorkflowScanParams, WorkflowScanResult,
};
use roder_tui::{TuiApp, TuiStartup};

use crate::McpStart;
use crate::RODER_STACK_SIZE;
use crate::args::{CliOptions, decode_response};
use crate::bootstrap::build_runtime_from_config;
use crate::roadmap_cli;
use crate::subcommands::app_server::resolve_local_app_server_feature_config;
use crate::subcommands::tui_launch::print_tui_exit_summary;

pub(crate) async fn run_roadmap_entrypoint(args: &[String]) -> anyhow::Result<()> {
    if args.is_empty() {
        return run_roadmap_tui(None).await;
    }
    if matches!(args.first().map(String::as_str), Some("open")) {
        let Some(plan) = args.get(1) else {
            anyhow::bail!("usage: roder roadmap open <plan>");
        };
        return run_roadmap_tui(Some(roadmap_tui_plan_path(plan))).await;
    }
    roadmap_cli::run_roadmap_cli(args).await
}

pub(crate) fn roadmap_entrypoint_opens_tui(args: &[String]) -> bool {
    args.is_empty() || matches!(args.first().map(String::as_str), Some("open"))
}

pub(crate) fn run_roadmap_tui_on_large_stack(args: Vec<String>) -> anyhow::Result<()> {
    std::thread::Builder::new()
        .name("roder-roadmap-tui".to_string())
        .stack_size(RODER_STACK_SIZE)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("roadmap TUI tokio runtime")
                .block_on(run_roadmap_entrypoint(&args))
        })?
        .join()
        .map_err(|panic| anyhow::anyhow!("roadmap TUI thread panicked: {panic:?}"))?
}

async fn run_roadmap_tui(plan: Option<String>) -> anyhow::Result<()> {
    let cli_options = CliOptions {
        startup: TuiStartup::RoadmapOpen { path: plan.clone() },
        mcp_start: McpStart::Background,
        ..CliOptions::default()
    };
    let (runtime, default_model) = build_runtime_from_config(cli_options).await?;
    if let Some(path) = plan.as_deref() {
        runtime.open_roadmap(path).await?;
        runtime.enter_roadmap_mode(path).await?;
    }
    let app_server = Arc::new(
        AppServer::with_feature_config(runtime, resolve_local_app_server_feature_config()?)
            .with_user_config_persistence(),
    );
    let client = LocalAppClient::new(app_server);
    let mut tui = Box::new(
        TuiApp::new_with_startup(
            client,
            default_model,
            TuiStartup::RoadmapOpen { path: plan },
        )
        .await?,
    );
    tui.run().await?;
    print_tui_exit_summary(&tui);
    Ok(())
}

pub(crate) fn roadmap_tui_plan_path(plan: &str) -> String {
    if plan.starts_with("roadmap/") {
        plan.to_string()
    } else if plan.ends_with(".md") {
        format!("roadmap/{plan}")
    } else {
        format!("roadmap/{plan}.md")
    }
}

pub(crate) async fn run_workflow_cli(args: &[String]) -> anyhow::Result<()> {
    let (runtime, _) = build_runtime_from_config(CliOptions::default()).await?;
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    match args.first().map(String::as_str) {
        Some("scan") => {
            let workspace = workflow_workspace_arg(args, 1);
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("workflow/scan")),
                    method: "workflow/scan".to_string(),
                    params: Some(serde_json::to_value(WorkflowScanParams {
                        workspace,
                        include_user: true,
                    })?),
                })
                .await;
            let result = decode_response::<WorkflowScanResult>(res)?;
            print_workflow_items(&result.scan.items);
            for error in result.scan.errors {
                eprintln!("error\t{}\t{}", error.path, error.message);
            }
        }
        Some("preview") => {
            let item_id = args.get(1).cloned();
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("workflow/preview")),
                    method: "workflow/preview".to_string(),
                    params: Some(serde_json::to_value(WorkflowPreviewParams {
                        workspace: None,
                        item_id,
                    })?),
                })
                .await;
            let result = decode_response::<WorkflowPreviewResult>(res)?;
            println!("{}", serde_json::to_string_pretty(&result.items)?);
        }
        Some("import") | Some("enable") => {
            let Some(item_id) = args.get(1) else {
                anyhow::bail!("usage: roder workflow import ITEM_ID [--approve-side-effects]");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("workflow/enable")),
                    method: "workflow/enable".to_string(),
                    params: Some(serde_json::to_value(WorkflowEnableParams {
                        workspace: None,
                        item_id: item_id.clone(),
                        approve_side_effects: args
                            .iter()
                            .any(|arg| arg == "--approve-side-effects"),
                    })?),
                })
                .await;
            let result = decode_response::<WorkflowEnableResult>(res)?;
            println!(
                "enabled\t{}\t{}\t{}",
                result.item.id, result.item.title, result.decision.source_hash
            );
        }
        _ => anyhow::bail!("usage: roder workflow <scan|preview [ITEM_ID]|import ITEM_ID>"),
    }
    Ok(())
}

fn workflow_workspace_arg(args: &[String], start: usize) -> Option<String> {
    args.get(start).and_then(|arg| {
        if arg == "--workspace" {
            args.get(start + 1).cloned()
        } else {
            None
        }
    })
}

fn print_workflow_items(items: &[roder_api::workflow::WorkflowImportItem]) {
    for item in items {
        let approval = if item.approval_required {
            "approval"
        } else {
            "passive"
        };
        println!(
            "{}\t{:?}\t{}\t{}\t{}",
            item.id, item.source.source_type, approval, item.title, item.source.path
        );
    }
}

pub(crate) async fn run_team_cli(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("attach") => {
            let mut team_id = None;
            let mut member_id = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--team" => {
                        team_id = args.get(i + 1).cloned();
                        i += 1;
                    }
                    "--member" => {
                        member_id = args.get(i + 1).cloned();
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
            }
            let Some(team_id) = team_id else {
                anyhow::bail!("roder team attach requires --team <team-id>");
            };
            let Some(member_id) = member_id else {
                anyhow::bail!("roder team attach requires --member <member-id>");
            };
            let cli_options = CliOptions {
                mcp_start: McpStart::Background,
                ..CliOptions::default()
            };
            let (runtime, default_model) = build_runtime_from_config(cli_options).await?;
            let app_server = Arc::new(
                AppServer::with_feature_config(runtime, resolve_local_app_server_feature_config()?)
                    .with_user_config_persistence(),
            );
            let client = LocalAppClient::new(app_server);
            let mut tui = TuiApp::new_with_startup(
                client,
                default_model,
                TuiStartup::TeamAttach { team_id, member_id },
            )
            .await?;
            tui.run().await?;
            print_tui_exit_summary(&tui);
            Ok(())
        }
        _ => anyhow::bail!("usage: roder team attach --team <team-id> --member <member-id>"),
    }
}
