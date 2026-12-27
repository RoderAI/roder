mod args;
mod io;

use anyhow::Context as _;
use base64::Engine as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
use crate::resume_picker::normalize_path;

pub(crate) use args::{ExecCli, ExecResume, parse_exec_cli};
use io::StopSignals;
pub(crate) use io::{OutputState, OutputWriter, print_diagnostic};

/// After a stop, how long the turn gets to wind down and output gets to drain.
const STOP_GRACE: Duration = Duration::from_secs(5);
const THREAD_PAGE_SIZE: usize = 100;

pub(crate) async fn run_exec_cli(args: &[String]) -> anyhow::Result<()> {
    if args::wants_help(args) {
        args::print_exec_help();
        return Ok(());
    }

    let mut options = parse_exec_cli(args)?;
    let _skip_git_repo_check = options.skip_git_repo_check;
    let resume_model = resume_model_override(&options)?;
    let prompt = io::resolve_prompt(options.prompt.take(), options.prompt_from_stdin)?;
    let cfg = roder_config::load_config()?;
    crate::args::resolve_effective_backend_and_model(&mut options.cli_options, &cfg)?;
    crate::require_native_backend(options.cli_options.backend, "exec")?;
    let (runtime, default_model) =
        crate::build_runtime_with_config(options.cli_options.clone(), cfg).await?;
    let app_server = Arc::new(AppServer::new(runtime));
    let client = LocalAppClient::new(app_server.clone());

    // Optional API transcript capture for debugging harness runs: wrap the
    // local client so every exec request/response/notification is recorded,
    // then write the JSONL transcript even when the turn fails.
    if let Some(path) = options.cli_options.record_api_transcript.clone() {
        let recorder = TranscriptRecorder::default();
        push_exec_transcript_header(&recorder)?;
        let client = RecordingAppClient::new(client, recorder.clone(), "exec");
        let result = run_exec_session(&client, &options, prompt, default_model, resume_model).await;
        crate::write_transcript(&path, &recorder)?;
        print_diagnostic(format_args!("API transcript: {}", path.display()));
        return result;
    }
    run_exec_session(&client, &options, prompt, default_model, resume_model).await
}

async fn run_exec_session<C: AppClient>(
    client: &C,
    options: &ExecCli,
    prompt: Option<String>,
    default_model: String,
    resume_model: Option<String>,
) -> anyhow::Result<()> {
    let input = turn_input_items(&options.images)?;
    let mut signals = StopSignals::listen()?;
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
        ExecResume::Last { all_directories } => {
            let directory = (!all_directories).then(|| Path::new(&cwd));
            last_thread_id(client, directory).await?
        }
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
                input,
                prompt,
                model_provider: None,
                model: resume_model,
                reasoning: options.effort.clone(),
                service_tier: options.service_tier.clone(),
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
        &mut signals,
        &mut output,
        &thread_id,
        &turn_id,
    )
    .await?;

    if let Some(items) = read_turn_items(client, &thread_id, &turn_id).await? {
        output.backfill_final_message(&items);
    }
    output.finish(&terminal)?;

    let stopped = matches!(terminal, TurnTerminalState::Stopped(_));
    let written = tokio::select! {
        written = output.drain() => written,
        // A reader may be slow, so wait for it, but never past a stop.
        () = signals.received() => OutputState::Closed,
        () = tokio::time::sleep(STOP_GRACE), if stopped => OutputState::Closed,
    };
    if let TurnTerminalState::Failed(error) | TurnTerminalState::Stopped(error) = terminal {
        anyhow::bail!("{error}");
    }
    if let OutputState::Failed(error) = written {
        anyhow::bail!("could not write output: {error}");
    }
    Ok(())
}

/// A resumed thread keeps its own model unless `--model` was given.
fn resume_model_override(options: &ExecCli) -> anyhow::Result<Option<String>> {
    if options.resume == ExecResume::New {
        return Ok(None);
    }
    let Some(model) = &options.model else {
        return Ok(None);
    };
    anyhow::ensure!(
        !model
            .model_id
            .eq_ignore_ascii_case(roder_api::catalog::MODEL_AUTO),
        "--model auto cannot be used with resume; name a model, or leave --model out to keep the thread's own"
    );
    Ok(Some(model.to_string()))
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

/// The server takes image data, not paths.
fn turn_input_items(images: &[PathBuf]) -> anyhow::Result<Vec<TurnInputItem>> {
    images
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path)
                .with_context(|| format!("failed to read --image {}", path.display()))?;
            let mime = image_mime(&bytes).with_context(|| {
                format!(
                    "--image {} is not a PNG, JPEG, GIF or WebP image",
                    path.display()
                )
            })?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            Ok(TurnInputItem {
                kind: "image".to_string(),
                text: None,
                path: None,
                image_url: Some(roder_api::media::data_url(mime, &encoded)),
            })
        })
        .collect()
}

fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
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

/// The most recently updated thread, only from `directory` when given.
async fn last_thread_id<C: AppClient>(
    client: &C,
    directory: Option<&Path>,
) -> anyhow::Result<String> {
    let directory = directory.map(normalize_path);
    let mut cursor = None;
    loop {
        let res = client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("exec-thread-list")),
                method: "thread/list".to_string(),
                params: Some(serde_json::to_value(ThreadListParams {
                    limit: Some(THREAD_PAGE_SIZE),
                    cursor: cursor.clone(),
                })?),
            })
            .await;
        let page = decode_response::<ThreadListResult>(res)?;
        let found = page.data.into_iter().find(|thread| {
            directory
                .as_deref()
                .is_none_or(|directory| normalize_path(Path::new(&thread.cwd)) == directory)
        });
        if let Some(thread) = found {
            return Ok(thread.id);
        }
        if page.next_cursor.is_none() || page.next_cursor == cursor {
            break;
        }
        cursor = page.next_cursor;
    }
    match directory {
        Some(directory) => anyhow::bail!(
            "no previous thread found in {}; use --all to look in every directory",
            directory.display()
        ),
        None => anyhow::bail!("no previous thread found"),
    }
}

async fn wait_for_turn<C: AppClient>(
    client: &C,
    notifications: &mut C::NotificationReceiver,
    signals: &mut StopSignals,
    output: &mut ExecOutput,
    thread_id: &str,
    turn_id: &str,
) -> anyhow::Result<TurnTerminalState> {
    let stopped = loop {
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
            () = signals.received() => break "interrupted".to_string(),
            // Nobody can see the rest of the turn, so do not pay for it.
            reason = output.stopped() => break reason,
        }
    };
    let interrupt = client.send_request(JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!("exec-turn-interrupt")),
        method: "turn/interrupt".to_string(),
        params: Some(serde_json::to_value(TurnInterruptParams {
            thread_id: thread_id.to_string(),
            turn_id: Some(turn_id.to_string()),
        })?),
    });
    let _ = tokio::time::timeout(STOP_GRACE, interrupt).await;
    Ok(TurnTerminalState::Stopped(stopped))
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
