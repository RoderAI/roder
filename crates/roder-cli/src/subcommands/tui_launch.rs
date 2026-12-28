use std::path::Path;
use std::sync::Arc;

use roder_api_transcript::{
    ApiTranscriptHeader, ApiTranscriptRecord, RecordedTerminalSize, SUPPORTED_SCHEMA_VERSION,
};
use roder_app_server::{
    AppClient, AppServer, LocalAppClient,
    transcript::{RecordingAppClient, TranscriptRecorder},
};
use roder_protocol::{
    JsonRpcRequest, RuntimeDrainStatus, Thread, ThreadListParams, ThreadListResult,
};
use roder_tui::{TuiApp, TuiRunOptions, TuiStartup};

use crate::McpStart;
#[cfg(feature = "antigravity")]
use crate::antigravity_setup;
#[cfg(feature = "antigravity")]
use crate::args::Backend;
use crate::args::{
    built_in_agent_backends, decode_response, parse_cli_options,
    resolve_effective_backend_and_model, selected_agent_backend, startup_model,
};
use crate::backend_relaunch;
use crate::bootstrap::build_runtime_with_config;
use crate::chrome;
use crate::packages;
use crate::resume_picker;
use crate::subcommands::app_server::resolve_local_app_server_feature_config;

pub(crate) async fn run_tui_session(args: &[String]) -> anyhow::Result<()> {
    // Ephemeral `-e <spec>` packages must export their env vars before the
    // registry/config below is built.
    let args = packages::apply_ephemeral_package_args(args)?;
    let mut cli_options = parse_cli_options(&args)?;
    cli_options.mcp_start = McpStart::Background;
    let cfg = roder_config::load_config()?;
    resolve_effective_backend_and_model(&mut cli_options, &cfg)?;
    #[cfg(feature = "antigravity")]
    if cli_options.backend == Backend::Antigravity && !antigravity_setup::prepare_tui().await? {
        return Ok(());
    }
    let enable_chrome = args.iter().any(|arg| arg == "--chrome");
    if cli_options.persistent {
        let (client, model, resume) =
            crate::desktop_daemon::terminal::attach(&cli_options, &cfg).await?;
        return run_client(
            client,
            cli_options,
            model,
            enable_chrome,
            None,
            Some(resume),
        )
        .await;
    }
    let selected_backend = selected_agent_backend(cli_options.backend)?;
    let (runtime, default_model) = build_runtime_with_config(cli_options.clone(), cfg).await?;
    let mut server =
        AppServer::with_feature_config(runtime, resolve_local_app_server_feature_config()?)
            .with_user_config_persistence();
    if let Some(backend) = selected_backend {
        server = server.with_agent_backend(backend);
    }
    let app_server = Arc::new(server);
    let client = LocalAppClient::new(app_server.clone());
    run_client(
        client,
        cli_options,
        default_model,
        enable_chrome,
        Some(app_server),
        None,
    )
    .await
}

async fn run_client<C: AppClient>(
    client: C,
    options: crate::CliOptions,
    default_model: String,
    enable_chrome: bool,
    app_server: Option<Arc<AppServer>>,
    resume: Option<String>,
) -> anyhow::Result<()> {
    let cli_backend = options.backend;
    let default_model = startup_model(cli_backend, options.model_ref.as_ref(), default_model);
    let mut startup = options.startup;
    let record_api_transcript = options.record_api_transcript;
    let record_ui_frames = options.record_ui_frames;

    if enable_chrome {
        // `--chrome` enables Chrome tools for the session; the browser extension
        // pairs over the remote WebSocket. Failure to enable is non-fatal.
        match chrome::enable_chrome_for_session(&client).await {
            Ok(status) => println!(
                "chrome tools enabled (mode {}, connected {})",
                status.mode.as_str(),
                status.connected
            ),
            Err(err) => eprintln!("could not enable chrome tools: {err}"),
        }
    }

    if matches!(startup, TuiStartup::ResumeMenu) {
        let threads = list_threads(&client).await?;
        let Some(thread_id) = resume_picker::pick_thread(&threads)? else {
            return Ok(());
        };
        startup = TuiStartup::ResumeThread(thread_id);
    }

    let tui_backend = roder_tui::AgentBackendChoice::from_id(cli_backend.id()).unwrap_or_default();
    let requested_backend = if let Some(path) = record_api_transcript {
        let recorder = TranscriptRecorder::default();
        push_transcript_header(&recorder, "tui")?;
        let recording_client = RecordingAppClient::new(client, recorder.clone(), "tui");
        let mut tui = TuiApp::new_with_startup_and_remote(
            recording_client,
            default_model,
            startup,
            app_server.clone().map(|server| server as _),
        )
        .await?
        .with_agent_backend(tui_backend)
        .with_default_model_kept(options.model_for_this_run)
        .with_available_agent_backends(built_in_agent_backends());
        let run = tui
            .run_with_options(TuiRunOptions {
                transcript_recorder: Some(recorder.clone()),
                record_ui_frames,
                detach_on_exit: options.persistent,
            })
            .await;
        finish_tui(app_server, run).await?;
        print_session_summary(&tui, resume.as_deref());
        write_transcript(&path, &recorder)?;
        println!("Transcript: {}", path.display());
        tui.requested_backend_switch().cloned()
    } else {
        let mut tui = TuiApp::new_with_startup_and_remote(
            client,
            default_model,
            startup,
            app_server.clone().map(|server| server as _),
        )
        .await?
        .with_agent_backend(tui_backend)
        .with_default_model_kept(options.model_for_this_run)
        .with_available_agent_backends(built_in_agent_backends());
        let run = tui
            .run_with_options(TuiRunOptions {
                detach_on_exit: options.persistent,
                ..Default::default()
            })
            .await;
        finish_tui(app_server, run).await?;
        if tui.requested_agent_backend().is_none() {
            print_session_summary(&tui, resume.as_deref());
        }
        tui.requested_backend_switch().cloned()
    };

    // The TUI has returned and the local runtime has had a bounded opportunity
    // to interrupt and drain owned turn tasks. Keep this hard exit as a final
    // process-wide guard until every optional third-party subprocess provider
    // proves equivalent cleanup semantics.
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    if let Some(switch) = requested_backend {
        // `/backend`, `/model <other-backend>/...`, or Ctrl+P backend switch:
        // restart on the chosen runtime (preserving any target `ModelRef`).
        if let Err(err) = backend_relaunch::relaunch(switch.backend.id(), switch.model_ref.as_ref())
        {
            eprintln!(
                "could not restart with the {} backend: {err}",
                switch.backend.id()
            );
            std::process::exit(1);
        }
    }
    std::process::exit(0);
}

async fn finish_tui(server: Option<Arc<AppServer>>, run: anyhow::Result<()>) -> anyhow::Result<()> {
    // A persistent terminal owns only its client connection, never the server.
    let Some(server) = server else { return run };
    server.shutdown_terminal_backends().await?;
    run?;
    let drain = server.drain_runtime(tui_shutdown_drain_timeout()).await;
    if drain.status != RuntimeDrainStatus::Clean {
        eprintln!(
            "warning: shutdown cleanup ended as {:?}: {} turn(s) and {} process(es) remain; resume affected threads or inspect /ps",
            drain.status,
            drain.remaining_turn_ids.len(),
            drain.remaining_process_ids.len(),
        );
    }
    Ok(())
}

async fn list_threads(client: &impl AppClient) -> anyhow::Result<Vec<Thread>> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/list")),
            method: "thread/list".to_string(),
            params: Some(serde_json::to_value(ThreadListParams {
                limit: Some(100),
                cursor: None,
            })?),
        })
        .await;
    let mut threads = decode_response::<ThreadListResult>(res)?.data;
    threads.retain(|thread| {
        !thread.preview.trim().is_empty() || !thread.name.as_deref().unwrap_or("").trim().is_empty()
    });
    threads.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    Ok(threads)
}

pub(crate) fn push_transcript_header(
    recorder: &TranscriptRecorder,
    frontend: &str,
) -> anyhow::Result<()> {
    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    recorder.push(ApiTranscriptRecord::Header(ApiTranscriptHeader {
        schema_version: SUPPORTED_SCHEMA_VERSION,
        created_at: time::OffsetDateTime::now_utc(),
        roder_version: env!("CARGO_PKG_VERSION").to_string(),
        cwd: std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "<unknown>".to_string()),
        terminal: RecordedTerminalSize { cols, rows },
        features: vec![frontend.to_string(), "app-server".to_string()],
        metadata: serde_json::Value::Null,
    }))
}

pub(crate) fn write_transcript(path: &Path, recorder: &TranscriptRecorder) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, recorder.jsonl())?;
    Ok(())
}

fn tui_shutdown_drain_timeout() -> std::time::Duration {
    let resolved = roder_config::load_config()
        .ok()
        .map(|config| {
            roder_config::resolve_lifecycle_config(config.lifecycle.as_ref(), config.tui.as_ref())
        })
        .unwrap_or_default();
    std::time::Duration::from_millis(resolved.shutdown_drain_timeout_ms)
}

pub(crate) fn print_tui_exit_summary<C>(tui: &TuiApp<C>)
where
    C: roder_app_server::AppClient,
{
    print_session_summary(tui, None);
}

fn print_session_summary<C: AppClient>(tui: &TuiApp<C>, resume: Option<&str>) {
    let summary = tui.exit_summary();
    println!("Thread: {}", summary.title);
    println!(
        "Saved as {} ({}, {} message{})",
        summary.thread_id,
        summary.model,
        summary.message_count,
        if summary.message_count == 1 { "" } else { "s" }
    );
    if let Some(command) = resume {
        println!("Detached. Reattach: {command} resume {}", summary.thread_id);
    } else {
        println!("Resume: {}", summary.resume_command);
    }
}
