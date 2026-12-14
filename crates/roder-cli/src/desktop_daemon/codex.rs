//! Flash delegates local Codex sessions to the installed CLI. Only the
//! status exit code crosses this boundary. Codex owns its credentials.
use super::*;

#[cfg(windows)]
mod windows;

pub(super) struct Login {
    pub directory: PathBuf,
    pub desktop: bool,
}

fn desktop_program() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows::desktop_program();
    #[cfg(target_os = "macos")]
    return [
        PathBuf::from("/Applications"),
        std::env::home_dir()?.join("Applications"),
    ]
    .into_iter()
    .map(|dir| dir.join("Codex.app/Contents/Resources/codex"))
    .find(|program| program.is_file());
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

pub(super) fn search_path(preferred: Option<&Path>) -> Option<std::ffi::OsString> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    #[cfg(target_os = "macos")]
    dirs.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Applications/Codex.app/Contents/Resources",
        ]
        .map(PathBuf::from),
    );
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/bin"));
    }
    std::env::join_paths(
        preferred
            .into_iter()
            .chain(dirs.iter().map(PathBuf::as_path)),
    )
    .ok()
}

pub(super) async fn detect() -> Option<Login> {
    let path = search_path(None)?;
    let desktop = desktop_program();
    let cli = std::env::split_paths(&path)
        .map(|dir| dir.join(format!("codex{}", std::env::consts::EXE_SUFFIX)))
        .find(|exe| exe.is_file() && Some(exe) != desktop.as_ref());
    for (program, desktop) in [(desktop, true), (cli, false)] {
        if let Some(exe) = program
            && signed_in(&exe, &path).await
        {
            return Some(Login {
                directory: exe.parent()?.to_owned(),
                desktop,
            });
        }
    }
    None
}

async fn signed_in(exe: &Path, path: &std::ffi::OsStr) -> bool {
    let mut command = tokio::process::Command::new(exe);
    command
        .env("PATH", path)
        .args(["login", "status"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(4), command.status()).await, Ok(Ok(status)) if status.success())
}

pub(super) fn unconfigured(options: &crate::CliOptions, cfg: &roder_config::Config) -> bool {
    !options.backend_explicit
        && options.model_ref.is_none()
        && matches!(options.startup, TuiStartup::NewThread)
        && cfg.backend.is_none()
        && cfg.provider.is_none()
        && cfg.model.is_none()
        && cfg.providers.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_detection_respects_explicit_choices() {
        let cfg = roder_config::Config::default();
        assert!(unconfigured(&crate::CliOptions::default(), &cfg));
        for args in [
            vec!["--backend".into(), "roder".into()],
            vec!["--model".into(), "roder/mock/mock".into()],
        ] {
            assert!(!unconfigured(&parse_cli_options(&args).unwrap(), &cfg));
        }
        assert!(!unconfigured(
            &crate::CliOptions::default(),
            &roder_config::Config {
                provider: Some("openai".into()),
                ..Default::default()
            }
        ));
    }
}
