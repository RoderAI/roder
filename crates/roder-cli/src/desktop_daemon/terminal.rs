//! Terminal daemons share the launch lock and pinned loopback transport with
//! Flash, but never its credentials, approval override, or follow-up queue.
use super::*;
use crate::bootstrap::runtime_config::{resolve_policy_mode, resolve_runtime_profile};
use roder_api::{policy_mode::PolicyMode, teams::AgentTeamDisplayMode};

struct Session {
    dir: PathBuf,
    args: Vec<String>,
}

fn session(
    project: &Path,
    options: &crate::CliOptions,
    cfg: &roder_config::Config,
) -> Result<Session> {
    let mode = match resolve_policy_mode(options, cfg)? {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "accept-all",
        PolicyMode::Bypass => "bypass",
    };
    let profile = resolve_runtime_profile(options, cfg)?.as_str();
    let mut args = vec![
        format!("--backend={}", options.backend.id()),
        format!("--mode={mode}"),
        format!("--profile={profile}"),
    ];
    if options.browser_use {
        args.push("--browser-use".into());
    }
    if let Some(display) = options.team_display {
        let value = match display {
            AgentTeamDisplayMode::Auto => "auto",
            AgentTeamDisplayMode::InProcess => "in-process",
            AgentTeamDisplayMode::Tmux => "tmux",
            AgentTeamDisplayMode::Iterm2 => "iterm2",
        };
        args.push(format!("--team-display={value}"));
    }
    // Only runtime options select a daemon. Resume IDs, transcript paths
    // and model choices belong to individual client connections.
    let key = Sha256::digest(args.join("\0").as_bytes());
    let dir = project_state_dir(project)?
        .join("terminal")
        .join(key.iter().map(|b| format!("{b:02x}")).collect::<String>())
        .join(options.backend.id());
    Ok(Session { dir, args })
}

pub(super) fn config(
    args: &[String],
    project: &Path,
) -> Result<(crate::CliOptions, roder_config::Config, PathBuf)> {
    let mut options = parse_cli_options(args)?;
    let cfg = roder_config::load_config()?;
    resolve_effective_backend_and_model(&mut options, &cfg)?;
    let dir = session(project, &options, &cfg)?.dir;
    private_dir(&dir)?;
    Ok((options, cfg, dir))
}

pub(crate) async fn attach(
    options: &crate::CliOptions,
    cfg: &roder_config::Config,
) -> Result<(RemoteAppClient, String, String)> {
    let project = std::env::current_dir()?;
    let Session { dir, mut args } = session(&project, options, cfg)?;
    private_dir(&dir)?;
    if resolve_policy_mode(options, cfg)? == PolicyMode::Bypass
        && cfg
            .policy_modes
            .as_ref()
            .and_then(|p| p.warn_on_bypass)
            .unwrap_or(false)
    {
        eprintln!("warning: bypass policy mode is active; tool approvals are auto-approved");
    }
    let mut resume = String::from("roder --persistent");
    if let Some(path) = std::env::var_os(roder_config::RODER_CONFIG_DIR_ENV)
        && let Some(path) = path.to_str().filter(|p| !p.chars().any(char::is_control))
    {
        #[cfg(unix)]
        let path = path.replace('\'', "'\\''");
        #[cfg(not(unix))]
        let path = path.replace('\'', "''");
        resume.push_str(&format!(" --config-dir '{path}'"));
    }
    resume.push(' ');
    resume.push_str(&args.join(" "));
    if let Some(model) = &options.model_ref {
        args.push(format!("--model={model}"));
    }
    let (client, info) = ensure_server(&args, &dir, &project, None, Frontend::Terminal).await?;
    Ok((client, info.model, resume))
}

/// Reclaim unused runtimes, not detached work. Hold the launch lock through
/// shutdown so a new terminal can't connect between the idle check and stop.
pub(super) async fn wait(
    dir: &Path,
    server: &AppServer,
    controller: &agent_node::AgentNodeController,
) -> Result<Option<File>> {
    let mut idle_since = tokio::time::Instant::now();
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);
    loop {
        tokio::select! {
            result = &mut interrupt => {
                result?;
                return Ok(None);
            }
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
        }
        if controller.has_connections() || !server.idle_for_update().await {
            idle_since = tokio::time::Instant::now();
        } else if idle_since.elapsed() >= Duration::from_secs(1800) {
            let gate = lock(&dir.join("launch.lock"))?;
            if gate.try_lock().is_ok()
                && !controller.has_connections()
                && server.idle_for_update().await
            {
                return Ok(Some(gate));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_terminal_uses_configured_approvals_without_explicit_mode() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cfg = roder_config::Config {
            policy_modes: Some(roder_config::PolicyModesConfig {
                default: Some("accept_all".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let options = parse_cli_options(&["--persistent".into()])?;
        let launch = session(root.path(), &options, &cfg)?;
        assert_eq!(
            parse_cli_options(&launch.args)?.policy_mode,
            Some(PolicyMode::AcceptAll)
        );
        Ok(())
    }

    #[test]
    fn persistent_terminal_isolates_policy_and_resumes_same_daemon() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cfg = roder_config::Config::default();
        let options = parse_cli_options(&["--persistent", "--mode=default"].map(String::from))?;
        assert!(options.persistent);
        let initial = session(root.path(), &options, &cfg)?;
        assert_ne!(
            initial.dir,
            project_state_dir(root.path())?.join(options.backend.id())
        );
        let mut args = initial.args;
        args.extend([
            "resume".into(),
            "running".into(),
            "--model=roder/mock/mock".into(),
        ]);
        let resumed = parse_cli_options(&args)?;
        assert_eq!(resumed.policy_mode, Some(PolicyMode::Default));
        assert!(matches!(&resumed.startup, TuiStartup::ResumeThread(id) if id == "running"));
        assert_eq!(session(root.path(), &resumed, &cfg)?.dir, initial.dir);
        for change in [
            "--mode=bypass",
            "--mode=accept-all",
            "--profile=eval",
            "--browser-use",
        ] {
            let mut changed = args.clone();
            changed.push(change.into());
            assert_ne!(
                session(root.path(), &parse_cli_options(&changed)?, &cfg)?.dir,
                initial.dir
            );
        }
        Ok(())
    }
}
