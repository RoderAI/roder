mod args;

use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::sync::Arc;

use roder_api_transcript::{ApiTranscriptHeader, ApiTranscriptRecord, SUPPORTED_SCHEMA_VERSION};
use roder_app_server::transcript::{RecordingAppClient, TranscriptRecorder};
use roder_app_server::{AppClient, AppNotificationReceiver, AppServer, LocalAppClient};
use roder_protocol::{
    JsonRpcRequest, ThreadListParams, ThreadListResult, ThreadReadParams, ThreadReadResult,
    ThreadStartParams, ThreadStartResult, TurnInputItem, TurnInterruptParams, TurnStartParams,
    TurnStartResult, WorkspaceCreateParams, WorkspaceCreateResult, WorkspaceRootInput,
};
use tokio::sync::broadcast;

use crate::decode_response;
use crate::exec_events::ExecEvent;
use crate::exec_output::{ExecOutput, TurnTerminalState};

pub(crate) use args::{ExecCli, ExecResume, parse_exec_cli};

pub(crate) async fn run_exec_cli(args: &[String]) -> anyhow::Result<()> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        args::print_exec_help();
        return Ok(());
    }

    let mut options = parse_exec_cli(args)?;
    let _skip_git_repo_check = options.skip_git_repo_check;
    let prompt = resolve_prompt(options.prompt.clone())?;
    let cfg = roder_config::load_config()?;
    crate::args::resolve_effective_backend_and_model(&mut options.cli_options, &cfg)?;
    crate::require_native_backend(options.cli_options.backend, "exec")?;
    let (runtime, default_model) =
        crate::build_runtime_with_config(options.cli_options.clone(), cfg).await?;
    let app_server = Arc::new(AppServer::new(runtime).with_user_config_persistence());
    let client = LocalAppClient::new(app_server.clone());

    // Optional API transcript capture for debugging harness runs: wrap the
    // local client so every exec request/response/notification is recorded,
    // then write the JSONL transcript even when the turn fails.
    if let Some(path) = options.cli_options.record_api_transcript.clone() {
        let recorder = TranscriptRecorder::default();
        push_exec_transcript_header(&recorder)?;
        let client = RecordingAppClient::new(client, recorder.clone(), "exec");
        let result = run_exec_session(&client, &options, prompt, default_model).await;
        crate::write_transcript(&path, &recorder)?;
        eprintln!("API transcript: {}", path.display());
        return result;
    }
    run_exec_session(&client, &options, prompt, default_model).await
}

async fn run_exec_session<C: AppClient>(
    client: &C,
    options: &ExecCli,
    prompt: Option<String>,
    default_model: String,
) -> anyhow::Result<()> {
    let mut notifications = client.subscribe_notifications();
    let mut output = ExecOutput::new(options.json, options.output_last_message.clone());
    let cwd = std::env::current_dir()?.display().to_string();

    let thread_id = match &options.resume {
        ExecResume::New => {
            let workspace = create_single_root_workspace(client, &cwd).await?;
            let (selection, model) =
                if default_model.eq_ignore_ascii_case(roder_api::catalog::MODEL_AUTO) {
                    (
                        Some(roder_protocol::ModelSelectChoice::Auto {
                            option_id: roder_api::catalog::MODEL_AUTO.to_string(),
                        }),
                        None,
                    )
                } else {
                    (None, Some(default_model))
                };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("exec-thread-start")),
                    method: "thread/start".to_string(),
                    params: Some(serde_json::to_value(ThreadStartParams {
                        selection,
                        workspace_id: workspace.0,
                        root_id: Some(workspace.1),
                        model,
                        model_provider: None,
                        reasoning: None,
                        cwd: None,
                        tool_allowlist: None,
                        service_tier: None,
                        developer_instructions: None,
                        external_tools: None,
                        mcp_auth_token: None,
                        runner: None,
                        ephemeral: options.ephemeral,
                    })?),
                })
                .await;
            let result = decode_response::<ThreadStartResult>(res)?;
            result.thread.id
        }
        ExecResume::Thread(thread_id) => {
            ensure_thread_exists(client, thread_id).await?;
            thread_id.clone()
        }
        ExecResume::Last => last_thread_id(client).await?,
    };

    output.emit_event(ExecEvent::ThreadStarted {
        thread_id: thread_id.clone(),
    })?;

    let turn_result = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("exec-turn-start")),
            method: "turn/start".to_string(),
            params: Some(serde_json::to_value(TurnStartParams {
                thread_id: thread_id.clone(),
                input: turn_input_items(&options.images),
                prompt,
                model_provider: None,
                model: None,
                reasoning: None,
                service_tier: None,
                supports_a2ui: false,
                developer_context: None,
                mcp_auth_token: None,
                policy_mode: None,
                task_ledger_required: options.task_ledger_required,
            })?),
        })
        .await;
    let TurnStartResult { turn_id } = decode_response::<TurnStartResult>(turn_result)?;

    let terminal = wait_for_turn(
        client,
        &mut notifications,
        &mut output,
        &thread_id,
        &turn_id,
    )
    .await?;

    if let Some(items) = read_turn_items(client, &thread_id, &turn_id).await? {
        output.backfill_final_message(&items);
    }
    output.finish(&terminal)?;

    if let TurnTerminalState::Failed(error) = terminal {
        anyhow::bail!("{error}");
    }
    Ok(())
}

pub(super) fn push_exec_transcript_header(recorder: &TranscriptRecorder) -> anyhow::Result<()> {
    recorder.push(ApiTranscriptRecord::Header(ApiTranscriptHeader {
        schema_version: SUPPORTED_SCHEMA_VERSION,
        created_at: time::OffsetDateTime::now_utc(),
        roder_version: env!("CARGO_PKG_VERSION").to_string(),
        cwd: std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "<unknown>".to_string()),
        terminal: roder_api_transcript::RecordedTerminalSize { cols: 0, rows: 0 },
        features: vec!["exec".to_string(), "app-server".to_string()],
        metadata: serde_json::Value::Null,
    }))
}

async fn create_single_root_workspace<C: AppClient>(
    client: &C,
    cwd: &str,
) -> anyhow::Result<(String, String)> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("exec-workspace-create")),
            method: "workspace/create".to_string(),
            params: Some(serde_json::to_value(WorkspaceCreateParams {
                name: None,
                roots: vec![WorkspaceRootInput {
                    path: cwd.to_string(),
                    name: None,
                }],
                default_root_path: Some(cwd.to_string()),
            })?),
        })
        .await;
    let result = decode_response::<WorkspaceCreateResult>(res)?;
    let root_id = result.workspace.default_root_id.clone();
    Ok((result.workspace.id, root_id))
}

fn resolve_prompt(prompt: Option<String>) -> anyhow::Result<Option<String>> {
    match prompt.as_deref() {
        Some("-") => read_stdin_prompt().map(Some),
        Some(_) => Ok(prompt),
        None if !std::io::stdin().is_terminal() => read_stdin_prompt().map(Some),
        None => Ok(None),
    }
}

fn read_stdin_prompt() -> anyhow::Result<String> {
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt)?;
    Ok(prompt)
}

fn turn_input_items(images: &[PathBuf]) -> Vec<TurnInputItem> {
    images
        .iter()
        .map(|path| TurnInputItem {
            kind: "image".to_string(),
            text: None,
            path: Some(path.display().to_string()),
            image_url: None,
        })
        .collect()
}

async fn ensure_thread_exists<C: AppClient>(client: &C, thread_id: &str) -> anyhow::Result<()> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("exec-thread-read")),
            method: "thread/read".to_string(),
            params: Some(serde_json::to_value(ThreadReadParams {
                thread_id: thread_id.to_string(),
                include_turns: false,
            })?),
        })
        .await;
    let result = decode_response::<ThreadReadResult>(res)?;
    if result.thread.is_none() {
        anyhow::bail!("thread {thread_id:?} was not found");
    }
    Ok(())
}

async fn last_thread_id<C: AppClient>(client: &C) -> anyhow::Result<String> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("exec-thread-list")),
            method: "thread/list".to_string(),
            params: Some(serde_json::to_value(ThreadListParams {
                limit: Some(1),
                cursor: None,
            })?),
        })
        .await;
    let result = decode_response::<ThreadListResult>(res)?;
    result
        .data
        .into_iter()
        .next()
        .map(|thread| thread.id)
        .ok_or_else(|| anyhow::anyhow!("no previous thread found"))
}

async fn wait_for_turn<C: AppClient>(
    client: &C,
    notifications: &mut C::NotificationReceiver,
    output: &mut ExecOutput,
    thread_id: &str,
    turn_id: &str,
) -> anyhow::Result<TurnTerminalState> {
    loop {
        tokio::select! {
            recv = notifications.recv() => {
                match recv {
                    Ok(notification) => {
                        if let Some(state) = output.process_notification(&notification, thread_id, turn_id)? {
                            return Ok(state);
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        output.emit_error(format!("warning: skipped {count} app-server notifications"))?;
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        return Ok(TurnTerminalState::Failed("app-server notification stream closed".to_string()));
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => {
                let _ = client
                    .send_request(JsonRpcRequest {
                        jsonrpc: "2.0".to_string(),
                        id: Some(serde_json::json!("exec-turn-interrupt")),
                        method: "turn/interrupt".to_string(),
                        params: Some(serde_json::to_value(TurnInterruptParams {
                            thread_id: thread_id.to_string(),
                            turn_id: Some(turn_id.to_string()),
                        })?),
                    })
                    .await;
                return Ok(TurnTerminalState::Failed("interrupted".to_string()));
            }
        }
    }
}

async fn read_turn_items<C: AppClient>(
    client: &C,
    thread_id: &str,
    turn_id: &str,
) -> anyhow::Result<Option<Vec<roder_protocol::Item>>> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("exec-thread-read-final")),
            method: "thread/read".to_string(),
            params: Some(serde_json::to_value(ThreadReadParams {
                thread_id: thread_id.to_string(),
                include_turns: true,
            })?),
        })
        .await;
    let result = decode_response::<ThreadReadResult>(res)?;
    Ok(result.thread.and_then(|thread| {
        thread
            .turns
            .unwrap_or_default()
            .into_iter()
            .find(|turn| turn.id == turn_id)
            .map(|turn| turn.items)
    }))
}
