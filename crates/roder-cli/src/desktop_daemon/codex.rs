//! Flash delegates local Codex sessions to the installed CLI. Only the
//! status exit code crosses this boundary. Codex owns its credentials.
use super::*;

pub(super) fn search_path() -> Option<std::ffi::OsString> {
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
    std::env::join_paths(dirs).ok()
}

pub(super) async fn signed_in() -> bool {
    let Some(path) = search_path() else {
        return false;
    };
    let mut command = tokio::process::Command::new("codex");
    command
        .env("PATH", path)
        .args(["login", "status"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(2), command.status()).await, Ok(Ok(status)) if status.success())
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
