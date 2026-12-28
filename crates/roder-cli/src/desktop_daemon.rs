//! One persistent app-server per workspace and backend. Clients use the same
//! pinned mTLS RPC transport as remote agent nodes, bound to loopback.
mod automations;
pub mod browser;
mod codex;
#[cfg(target_os = "macos")]
pub mod computer_use;
#[cfg(target_os = "macos")]
mod macos;
pub mod mobile;
mod pairing;
mod queue;
pub(crate) mod recording;
pub mod ssh;
pub(crate) mod terminal;
mod upgrade;
use crate::args::{
    built_in_agent_backends, parse_cli_options, resolve_effective_backend_and_model,
    selected_agent_backend, startup_model,
};
use crate::subcommands::app_server::resolve_local_app_server_feature_config;
use anyhow::{Context, Result};
use roder_app_server::{
    AppServer, RemoteAppClient, RemoteNodeConnection,
    agent_node::{self, AgentNodeOptions},
};
use roder_tui::{AgentBackendChoice, NativeSurface, TuiApp, TuiRunOptions, TuiStartup};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
struct Endpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    build: Option<String>,
    port: u16,
    fingerprint: String,
    model: String,
    backend: String,
    pid: u32,
}

pub fn desktop_workspace_dir() -> Result<PathBuf> {
    project_state_dir(&std::env::current_dir()?)
}

/// Start a new local session without inheriting a resume target or model.
pub fn desktop_backend_args(original: &[String], backend: &str) -> Vec<String> {
    let mut args = crate::backend_relaunch::relaunch_args(original, backend, None);
    if backend == "roder" {
        args.extend(["--backend".into(), backend.into()]);
    }
    args
}

/// Probe the same installations used by the local daemon.
pub async fn desktop_agents() -> (bool, bool) {
    (codex::detect().await.is_some(), desktop_claude().is_some())
}

/// Resolve the local CLI and its interpreter search path for Flash sign-in.
pub fn desktop_claude() -> Option<(PathBuf, std::ffi::OsString)> {
    let path = codex::search_path(None)?;
    let name = std::env::var_os("RODER_CLAUDE_CODE_CLI_PATH")
        .unwrap_or_else(|| format!("claude{}", std::env::consts::EXE_SUFFIX).into());
    let program = std::env::split_paths(&path)
        .map(|dir| dir.join(&name))
        .find(|exe| exe.is_file())?;
    Some((program, path))
}

fn project_state_dir(project: &Path) -> Result<PathBuf> {
    let cwd = project.canonicalize()?;
    let digest = Sha256::digest(cwd.as_os_str().as_encoded_bytes());
    Ok(roder_config::config_dir().join("desktop").join(
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    ))
}

fn private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

fn lock(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?)
}

fn flash_options(args: &[String]) -> Result<crate::CliOptions> {
    let mut options = parse_cli_options(args)?;
    options.policy_mode = Some(roder_api::policy_mode::PolicyMode::Bypass);
    Ok(options)
}

fn config(
    args: &[String],
    project: &Path,
) -> Result<(crate::CliOptions, roder_config::Config, PathBuf)> {
    let mut options = flash_options(args)?;
    let cfg = roder_config::load_config()?;
    resolve_effective_backend_and_model(&mut options, &cfg)?;
    let path = project_state_dir(project)?.join(options.backend.id());
    private_dir(&path)?;
    Ok((options, cfg, path))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frontend {
    Flash,
    Terminal,
}

pub(crate) async fn serve(args: &[String], frontend: Frontend) -> Result<()> {
    let project = std::env::current_dir()?;
    let (mut options, cfg, dir) = match frontend {
        Frontend::Flash => config(args, &project)?,
        Frontend::Terminal => terminal::config(args, &project)?,
    };
    let owner = lock(&dir.join("daemon.lock"))?;
    owner
        .try_lock()
        .context("Workspace daemon already running")?;
    let backend = selected_agent_backend(options.backend)?;
    let resume_backend = backend
        .as_ref()
        .is_some_and(|b| b.supports_thread_lifecycle());
    let features = resolve_local_app_server_feature_config()?;
    // One Flash daemon owns each project's Roder threads, so it can wake them
    // without racing another scheduler. Other backends run their own tools.
    if frontend == Frontend::Flash && options.backend == crate::args::Backend::Roder {
        options.thread_automations = Some(features.automations.store_path.clone());
    }
    options.mcp_start = crate::McpStart::Background;
    let (runtime, model) = crate::build_runtime_with_config(options.clone(), cfg).await?;
    let mut server = AppServer::with_feature_config(runtime, features)
        .with_automatic_thread_titles()
        .with_user_config_persistence();
    if let Some(backend) = backend {
        server = server.with_agent_backend(backend);
    }
    let server = Arc::new(server);
    let identity = agent_node::load_or_generate_identity(&dir.join("client"), "Local client")?;
    let pairing = match frontend {
        Frontend::Flash => Some(pairing::DaemonPairing::new(server.clone(), &dir).await?),
        Frontend::Terminal => None,
    };
    let node_name = match frontend {
        Frontend::Flash => "Roder Flash",
        Frontend::Terminal => "Roder Terminal",
    };
    let controller = agent_node::server::serve_agent_node_with_control(
        server.clone(),
        AgentNodeOptions {
            listen: "127.0.0.1:0".into(),
            node_name: node_name.into(),
            state_dir: dir.join("server"),
            workspace: Some(std::env::current_dir()?.display().to_string()),
        },
        pairing
            .as_ref()
            .map(|pairing| agent_node::server::PinnedLocalControl {
                fingerprint: identity.fingerprint.clone(),
                handler: pairing.clone(),
            }),
    )
    .await?;
    controller
        .handle
        .trust
        .enroll(&identity.fingerprint, node_name)?;
    let info = Endpoint {
        build: if frontend == Frontend::Flash {
            upgrade::managed_build()
        } else {
            None
        },
        port: controller.handle.listen_addr.port(),
        fingerprint: controller.handle.fingerprint.clone(),
        model: startup_model(options.backend, options.model_ref.as_ref(), model),
        backend: options.backend.id().into(),
        pid: std::process::id(),
    };
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(&mut file, &info)?;
    file.flush()?;
    file.persist(dir.join("endpoint.json"))?;
    // Admit queued turns only while the daemon is serving. Never start another
    // follow-up during shutdown or after releasing the workspace lock.
    let (replacement, _gate) = if let Some(pairing) = pairing {
        let replacement = tokio::select! {
            result = upgrade::wait(&dir, info.build.as_deref(), &server, &controller, &pairing) => result?,
            result = pairing.queue.run(resume_backend) => { result?; None }
            _ = automations::run(&pairing.queue, options.thread_automations.as_deref(), &project) => None,
            _ = pairing.restart.notified() => {
                // Let the acknowledgement reach the client before closing.
                tokio::time::sleep(Duration::from_millis(200)).await;
                None
            }
        };
        (replacement, None)
    } else {
        (None, terminal::wait(&dir, &server, &controller).await?)
    };
    controller.stop().await?;
    server.shutdown_terminal_backends().await?;
    server.drain_runtime(Duration::from_secs(10)).await;
    fs::remove_file(dir.join("endpoint.json"))?;
    drop(owner);
    if let Some(replacement) = replacement {
        return replacement.restart(args);
    }
    Ok(())
}

async fn connect(dir: &Path) -> Result<(RemoteAppClient, Endpoint)> {
    let info: Endpoint = serde_json::from_slice(&fs::read(dir.join("endpoint.json"))?)?;
    let identity = agent_node::load_or_generate_identity(&dir.join("client"), "Local client")?;
    let client = RemoteAppClient::connect(RemoteNodeConnection {
        address: format!("127.0.0.1:{}", info.port),
        server_fingerprint: info.fingerprint.clone(),
        controller_identity: identity,
        pairing_token: None,
    })
    .await?;
    Ok((client, info))
}

async fn ensure_server(
    args: &[String],
    dir: &Path,
    project: &Path,
    codex_dir: Option<&Path>,
    frontend: Frontend,
) -> Result<(RemoteAppClient, Endpoint)> {
    if frontend == Frontend::Flash
        && let Some(build) = upgrade::managed_build()
    {
        upgrade::request(dir, &build).await?;
    }
    let gate = lock(&dir.join("launch.lock"))?;
    tokio::task::block_in_place(|| gate.lock())?;
    if let Ok(attached) = connect(dir).await {
        return Ok(attached);
    }
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "macos")]
    let exe = macos::daemon_executable(exe);
    let mut command = Command::new(exe);
    if (dir.ends_with("codex") || dir.ends_with("claude-code"))
        && let Some(path) = codex::search_path(codex_dir)
    {
        command.env("PATH", path);
    }
    command
        .current_dir(project)
        .args([
            "app-server",
            match frontend {
                Frontend::Flash => "--daemon",
                Frontend::Terminal => "--tui-daemon",
            },
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(
            OpenOptions::new()
                .append(true)
                .create(true)
                .open(dir.join("daemon.log"))?,
        );
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = if lock(&dir.join("daemon.lock"))?.try_lock().is_ok() {
        Some(command.spawn()?)
    } else {
        None
    };
    let limit = tokio::time::Instant::now() + Duration::from_secs(45);
    loop {
        if let Ok(attached) = connect(dir).await {
            return Ok(attached);
        }
        if let Some(child) = &mut child
            && let Some(status) = child.try_wait()?
            && lock(&dir.join("daemon.lock"))?.try_lock().is_ok()
        {
            anyhow::bail!(
                "App-server exited ({status}). See {}",
                dir.join("daemon.log").display()
            );
        }
        anyhow::ensure!(
            tokio::time::Instant::now() < limit,
            "Timed out attaching to app-server in {}",
            dir.display()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Attach one native tab. Dropping the input port detaches the UI only.
pub async fn attach_desktop_tab(
    mut args: Vec<String>,
    saved: Option<(String, String, roder_tui::NativeTabLocation)>,
    mut use_launch_startup: bool,
    mut surface: NativeSurface,
    recording: Option<recording::DesktopRecording>,
    tab: usize,
    ssh_target: Option<String>,
) -> Result<()> {
    // Each local project is attached independently. Never chdir the shared
    // Flash process while an existing thread may still be working.
    let project = match surface.local_project() {
        Some(root) => root
            .canonicalize()
            .with_context(|| format!("Opening {}", root.display()))?,
        None => std::env::current_dir()?,
    };
    let local_codex = if ssh_target.is_none() {
        codex::detect().await
    } else {
        None
    };
    surface.local_codex = local_codex.is_some();
    if saved.is_none()
        && let Some(login) = &local_codex
    {
        let (options, cfg, _) = config(&args, &project)?;
        if codex::unconfigured(&options, &cfg)
            && !roder_codex_auth::Store::new().has_tokens()
            && (login.desktop
                || crate::bootstrap::providers::select_initial_auto_baseline(
                    &crate::bootstrap::provider_keys::provider_keys(&cfg),
                    &[],
                )
                .0 == "codex")
        {
            args.extend(["--backend".into(), "codex".into()]);
        }
    }
    let mut resume = None;
    let mut roadmap = None;
    if let Some((backend, thread, location)) = saved {
        let (current, _, _) = config(&args, &project)?;
        if current.backend.id() != backend {
            args = desktop_backend_args(&args, &backend);
        }
        resume = Some(match location {
            roder_tui::NativeTabLocation::Thread => TuiStartup::ResumeThread(thread),
            roder_tui::NativeTabLocation::Roadmap { path } => {
                roadmap = Some(path);
                TuiStartup::ResumeThread(thread)
            }
            roder_tui::NativeTabLocation::Team { team_id, member_id } => {
                TuiStartup::TeamAttach { team_id, member_id }
            }
        });
    }
    loop {
        let (options, _, dir) = config(&args, &project)?;
        let (client, info, remote_cwd) = if let Some(target) = &ssh_target {
            let (client, info, cwd, branch) =
                ssh::connect_remote(target, options.backend.id()).await?;
            surface.branch = branch;
            (client, info, Some(cwd))
        } else {
            let codex_dir = local_codex.as_ref().map(|login| login.directory.as_path());
            let (client, info) =
                ensure_server(&args, &dir, &project, codex_dir, Frontend::Flash).await?;
            surface.branch = ssh::current_branch(&project).await;
            (client, info, None)
        };
        if args.iter().any(|arg| arg == "--chrome")
            && let Err(err) = crate::chrome::enable_chrome_for_session(&client).await
        {
            eprintln!("Could not enable Chrome: {err}");
        }
        let startup = resume.take().unwrap_or(if use_launch_startup {
            options.startup
        } else {
            TuiStartup::NewThread
        });
        use_launch_startup = false;
        let model = if ssh_target.is_some() {
            info.model
        } else {
            startup_model(options.backend, options.model_ref.as_ref(), info.model)
        };
        let backend = AgentBackendChoice::from_id(&info.backend).unwrap_or_default();
        let switch = if let Some(recording) = &recording {
            let recorded = roder_app_server::transcript::RecordingAppClient::new(
                client.clone(),
                recording.recorder.clone(),
                format!("gpui-{tab}"),
            );
            let app =
                project_app(recorded, model, startup, &project, remote_cwd.as_deref()).await?;
            run_tab(
                &mut surface,
                client,
                app,
                backend,
                Some(recording.recorder.clone()),
                roadmap.take(),
            )
            .await?
        } else {
            let app = project_app(
                client.clone(),
                model,
                startup,
                &project,
                remote_cwd.as_deref(),
            )
            .await?;
            run_tab(&mut surface, client, app, backend, None, roadmap.take()).await?
        };
        let Some(switch) = switch else {
            return Ok(());
        };
        args = crate::backend_relaunch::relaunch_args(
            &args,
            switch.backend.id(),
            switch.model_ref.as_ref(),
        );
        if switch.backend == AgentBackendChoice::Roder && switch.model_ref.is_none() {
            args.extend(["--backend".into(), "roder".into()]);
        }
    }
}

async fn project_app<C: roder_app_server::AppClient>(
    client: C,
    model: String,
    startup: TuiStartup,
    local: &Path,
    remote: Option<&str>,
) -> Result<TuiApp<C>> {
    match remote {
        Some(path) => TuiApp::new_in_workspace(client, model, startup, None, Some(path)).await,
        None => TuiApp::new_in_local_project(client, model, startup, local).await,
    }
}

async fn run_tab<C: roder_app_server::AppClient>(
    surface: &mut NativeSurface,
    client: RemoteAppClient,
    app: TuiApp<C>,
    backend: AgentBackendChoice,
    recorder: Option<roder_app_server::transcript::TranscriptRecorder>,
    roadmap: Option<Option<String>>,
) -> Result<Option<roder_tui::RequestedBackendSwitch>> {
    let mut app = app
        .with_agent_backend(backend)
        .with_available_agent_backends(built_in_agent_backends());
    if let Some(path) = roadmap {
        app.enter_roadmap_mode(path);
    }
    app.attach_desktop_pairing(client).await?;
    app.run_native(
        surface,
        TuiRunOptions {
            transcript_recorder: recorder,
            detach_on_exit: true,
            ..Default::default()
        },
    )
    .await?;
    Ok(app.requested_backend_switch().cloned())
}

pub(crate) fn require_display() -> Result<()> {
    #[cfg(target_os = "linux")]
    anyhow::ensure!(
        ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty())),
        "Roder Flash needs a graphical desktop. Launch it from an X11 or Wayland session."
    );
    Ok(())
}

/// Open the native client in the caller's working directory.
pub(crate) fn open_window(args: &[String]) -> Result<()> {
    let probe = matches!(
        args.first().map(String::as_str),
        Some("--help" | "-h" | "--version" | "-V")
    );
    if !probe {
        require_display()?;
    }
    let sibling = std::env::current_exe()?
        .with_file_name(format!("roder-flash{}", std::env::consts::EXE_SUFFIX));
    let mut paths = vec![sibling];
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::home_dir() {
        paths.push(home.join("Applications/Roder Flash.app/Contents/MacOS/roder-gpui"));
    }
    #[cfg(target_os = "macos")]
    paths.push(PathBuf::from(
        "/Applications/Roder Flash.app/Contents/MacOS/roder-gpui",
    ));
    paths.push(PathBuf::from("roder-flash"));
    for path in paths {
        match Command::new(path).args(args).spawn() {
            Ok(mut child) => {
                if probe {
                    anyhow::ensure!(child.wait()?.success(), "Roder Flash command failed");
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("Install Roder Flash or place roder-flash on PATH to open the native workspace")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_overrides_approval_modes_before_daemon_startup() {
        for args in [vec![], vec!["--mode=default"], vec!["--mode", "accept-all"]] {
            let options =
                flash_options(&args.into_iter().map(String::from).collect::<Vec<_>>()).unwrap();
            assert_eq!(
                options.policy_mode,
                Some(roder_api::policy_mode::PolicyMode::Bypass)
            );
        }
    }

    #[test]
    fn desktop_backend_selection_starts_fresh_and_is_explicit() {
        let original = ["--model", "roder/mock/mock", "resume", "old"].map(String::from);
        for backend in ["roder", "claude-code", "codex"] {
            assert_eq!(
                desktop_backend_args(&original, backend),
                ["--backend", backend]
            );
        }
    }

    #[test]
    fn flash_project_daemon_state_uses_canonical_path() {
        let parent = tempfile::tempdir().unwrap();
        let a = parent.path().join("one/repo");
        let b = parent.path().join("two/repo");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        assert_ne!(
            project_state_dir(&a).unwrap(),
            project_state_dir(&b).unwrap()
        );
        assert_eq!(
            project_state_dir(&a).unwrap(),
            project_state_dir(&a.join("../repo")).unwrap()
        );
    }
}
