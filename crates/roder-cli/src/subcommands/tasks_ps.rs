use std::sync::Arc;

use roder_app_server::{AppServer, LocalAppClient};
use roder_protocol::{
    JsonRpcRequest, ProcessesGetParams, ProcessesGetResult, ProcessesListParams,
    ProcessesListResult, ProcessesStopAllParams, ProcessesStopAllResult, ProcessesStopParams,
    ProcessesStopResult, TasksCancelParams, TasksCancelResult, TasksGetParams, TasksGetResult,
    TasksListResult, TasksSubmitParams, TasksSubmitResult,
};

use crate::args::{CliOptions, decode_response};
use crate::bootstrap::build_runtime_from_config;
use crate::subcommands::memory::one_line;

pub(crate) async fn run_tasks_cli(args: &[String]) -> anyhow::Result<()> {
    let (runtime, _) = build_runtime_from_config(CliOptions::default()).await?;
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    match args.first().map(String::as_str) {
        Some("submit") => {
            let Some(executor_id) = args.get(1) else {
                anyhow::bail!("roder tasks submit requires an executor id");
            };
            let input = match args.get(2) {
                Some(raw) => serde_json::from_str(raw)?,
                None => serde_json::json!({}),
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("tasks/submit")),
                    method: "tasks/submit".to_string(),
                    params: Some(serde_json::to_value(TasksSubmitParams {
                        executor_id: executor_id.clone(),
                        input,
                        thread_id: None,
                        turn_id: None,
                        workspace: None,
                    })?),
                })
                .await;
            let submitted = decode_response::<TasksSubmitResult>(res)?.task;
            println!(
                "{}\t{}\t{:?}\t{}",
                submitted.task_id, submitted.executor_id, submitted.state, submitted.spec.kind
            );
            loop {
                let result = task_get(&client, &submitted.task_id).await?;
                if matches!(
                    result.task.state,
                    roder_api::tasks::TaskState::Completed
                        | roder_api::tasks::TaskState::Failed
                        | roder_api::tasks::TaskState::Cancelled
                ) {
                    for entry in result.logs {
                        print!("{}", entry.chunk);
                    }
                    println!(
                        "\n{}\t{}\t{:?}",
                        result.task.task_id, result.task.executor_id, result.task.state
                    );
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }
        Some("list") => {
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("tasks/list")),
                    method: "tasks/list".to_string(),
                    params: None,
                })
                .await;
            for task in decode_response::<TasksListResult>(res)?.tasks {
                println!(
                    "{}\t{}\t{:?}\t{}",
                    task.task_id, task.executor_id, task.state, task.spec.kind
                );
            }
        }
        Some("show") => {
            let Some(task_id) = args.get(1) else {
                anyhow::bail!("roder tasks show requires a task id");
            };
            let result = task_get(&client, task_id).await?;
            println!(
                "{}\t{}\t{:?}",
                result.task.task_id, result.task.executor_id, result.task.state
            );
            for entry in result.logs {
                print!("{}", entry.chunk);
            }
        }
        Some("cancel") => {
            let Some(task_id) = args.get(1) else {
                anyhow::bail!("roder tasks cancel requires a task id");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("tasks/cancel")),
                    method: "tasks/cancel".to_string(),
                    params: Some(serde_json::to_value(TasksCancelParams {
                        task_id: task_id.clone(),
                        reason: Some("cli cancel".to_string()),
                    })?),
                })
                .await;
            let result = decode_response::<TasksCancelResult>(res)?;
            println!("cancelled: {}", result.cancelled);
        }
        _ => anyhow::bail!("usage: roder tasks <submit EXECUTOR JSON|list|show ID|cancel ID>"),
    }
    Ok(())
}

pub(crate) async fn task_get(
    client: &LocalAppClient,
    task_id: &str,
) -> anyhow::Result<TasksGetResult> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("tasks/get")),
            method: "tasks/get".to_string(),
            params: Some(serde_json::to_value(TasksGetParams {
                task_id: task_id.to_string(),
            })?),
        })
        .await;
    decode_response::<TasksGetResult>(res)
}

pub(crate) async fn run_ps_cli(args: &[String]) -> anyhow::Result<()> {
    let (runtime, _) = build_runtime_from_config(CliOptions::default()).await?;
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    match args.first().map(String::as_str) {
        None => {
            let result = processes_list(&client, false).await?;
            for process in result.processes {
                println!("{}", process_cli_row(&process));
            }
        }
        Some("--all" | "all") => {
            let result = processes_list(&client, true).await?;
            for process in result.processes {
                println!("{}", process_cli_row(&process));
            }
        }
        Some("show") => {
            let Some(process_id) = args.get(1) else {
                anyhow::bail!("usage: roder ps show PROCESS_ID");
            };
            let result = process_get(&client, process_id, Some(4096)).await?;
            if let Some(process) = result.process {
                println!("{}", process_cli_row(&process));
                for output in result.output {
                    print!("{}", output.chunk);
                }
            }
        }
        Some("stop") => {
            let Some(process_id) = args.get(1) else {
                anyhow::bail!("usage: roder ps stop PROCESS_ID");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("processes/stop")),
                    method: "processes/stop".to_string(),
                    params: Some(serde_json::to_value(ProcessesStopParams {
                        process_id: process_id.clone(),
                        reason: Some("cli ps stop".to_string()),
                    })?),
                })
                .await;
            let result = decode_response::<ProcessesStopResult>(res)?.result;
            println!("{}\tstopped: {}", result.process_id, result.stopped);
        }
        Some("stop-all") => {
            let confirm = args.iter().any(|arg| arg == "--confirm");
            if !confirm {
                anyhow::bail!("usage: roder ps stop-all --confirm");
            }
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("processes/stopAll")),
                    method: "processes/stopAll".to_string(),
                    params: Some(serde_json::to_value(ProcessesStopAllParams {
                        reason: Some("cli ps stop-all".to_string()),
                    })?),
                })
                .await;
            let result = decode_response::<ProcessesStopAllResult>(res)?;
            let stopped = result
                .results
                .iter()
                .filter(|result| result.stopped)
                .count();
            println!("stopped: {stopped}");
        }
        Some(process_id) => {
            let result = process_get(&client, process_id, Some(4096)).await?;
            if let Some(process) = result.process {
                println!("{}", process_cli_row(&process));
                for output in result.output {
                    print!("{}", output.chunk);
                }
            }
        }
    }
    Ok(())
}

async fn processes_list(
    client: &LocalAppClient,
    include_completed: bool,
) -> anyhow::Result<ProcessesListResult> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("processes/list")),
            method: "processes/list".to_string(),
            params: Some(serde_json::to_value(ProcessesListParams {
                include_completed,
            })?),
        })
        .await;
    decode_response::<ProcessesListResult>(res)
}

async fn process_get(
    client: &LocalAppClient,
    process_id: &str,
    output_bytes: Option<usize>,
) -> anyhow::Result<ProcessesGetResult> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("processes/get")),
            method: "processes/get".to_string(),
            params: Some(serde_json::to_value(ProcessesGetParams {
                process_id: process_id.to_string(),
                output_bytes,
            })?),
        })
        .await;
    decode_response::<ProcessesGetResult>(res)
}

pub(crate) fn process_cli_row(process: &roder_api::processes::ProcessDescriptor) -> String {
    format!(
        "{}\t{}\t{:?}\t{}\t{}",
        process.process_id,
        process_state_label(&process.state),
        process.origin,
        process.task_id.as_deref().unwrap_or("-"),
        one_line(&process.command_summary)
    )
}

fn process_state_label(state: &roder_api::processes::ProcessState) -> &'static str {
    match state {
        roder_api::processes::ProcessState::Starting => "starting",
        roder_api::processes::ProcessState::Running => "running",
        roder_api::processes::ProcessState::Stopping => "stopping",
        roder_api::processes::ProcessState::Exited { .. } => "exited",
        roder_api::processes::ProcessState::Failed { .. } => "failed",
        roder_api::processes::ProcessState::Stopped => "stopped",
    }
}
