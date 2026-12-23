use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use anyhow::Context;
use tokio::process::Command;
use tokio::task::JoinSet;

/// Opens links and files in the background, on the computer the user is at.
#[derive(Default)]
pub(crate) struct Openers {
    running: JoinSet<Result<(), String>>,
}

impl Openers {
    /// `target` is a URL or an absolute path. `rex` is the program from
    /// [`rex_program`], when Roder runs in a Rex terminal.
    pub(crate) fn open(&mut self, target: String, rex: Option<PathBuf>) {
        self.running.spawn(async move {
            open(&target, rex)
                .await
                .map_err(|error| format!("Could not open {target}: {error:#}"))
        });
    }

    /// Errors from targets that failed to open since the last call.
    pub(crate) fn failures(&mut self) -> Vec<String> {
        std::iter::from_fn(|| self.running.try_join_next())
            .filter_map(|result| result.unwrap_or_else(|error| Err(error.to_string())).err())
            .collect()
    }
}

/// The `rex` command when this process runs in a Rex terminal. The person
/// looking at that terminal may be on another computer.
pub(crate) fn rex_program() -> Option<PathBuf> {
    std::io::stdout()
        .is_terminal()
        .then(|| rex_program_from(|name| std::env::var_os(name)))?
}

fn rex_program_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name| var(name).filter(|value| !value.is_empty());
    // tmux may have been started from another terminal than the one in use.
    if var("REX_BLOCK").is_none() || var("TMUX").is_some() {
        return None;
    }
    let name = PathBuf::from("rex");
    Some(var("REX_BIN_DIR").map_or(name.clone(), |dir| PathBuf::from(dir).join(name)))
}

async fn open(target: &str, rex: Option<PathBuf>) -> anyhow::Result<()> {
    if let Some(rex) = rex {
        // Sends files through the terminal and forwards localhost links. It can
        // keep running until a sign-in finishes.
        match Command::new(&rex)
            .args(["open", target])
            .stdin(Stdio::null())
            .output()
            .await
        {
            Ok(output) if output.status.success() => return Ok(()),
            // Opening it here instead could show it on a screen nobody is at.
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let reason = stderr.lines().rev().find(|line| !line.trim().is_empty());
                anyhow::bail!(
                    "{}",
                    reason.map_or_else(
                        || format!("rex open exited with {}", output.status),
                        |reason| reason.trim().trim_start_matches("Error: ").to_owned(),
                    )
                );
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("running rex open"),
        }
    }
    let mut errors = Vec::new();
    for program in browser_programs() {
        let status = Command::from(program.command(target)).status().await;
        match status {
            Ok(status) if status.success() || program.reports_failure_on_success() => {
                return Ok(());
            }
            Ok(status) => errors.push(format!("{} exited with {status}", program.label())),
            Err(error) => errors.push(format!("{} failed: {error}", program.label())),
        }
    }
    anyhow::bail!(errors.join("; "))
}

/// Opens a page in the browser on this machine, even when the user is at
/// another one.
pub(crate) fn open_url_on_this_machine(url: &str) -> anyhow::Result<()> {
    let mut errors = Vec::new();
    for program in browser_programs() {
        match program.command(url).spawn() {
            Ok(_) => return Ok(()),
            Err(err) => errors.push(format!("{} failed: {err}", program.label())),
        }
    }
    anyhow::bail!("failed to open browser: {}", errors.join("; "))
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
enum BrowserProgram {
    Open,
    XdgOpen,
    WslView,
    Explorer,
    Rundll32,
}

impl BrowserProgram {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::XdgOpen => "xdg-open",
            Self::WslView => "wslview",
            Self::Explorer => "explorer.exe",
            Self::Rundll32 => "rundll32",
        }
    }

    /// Explorer exits with 1 even after opening its argument.
    fn reports_failure_on_success(self) -> bool {
        matches!(self, Self::Explorer)
    }

    /// Any output would land on top of the TUI.
    fn command(self, target: &str) -> StdCommand {
        let mut command = StdCommand::new(self.label());
        if matches!(self, Self::Rundll32) {
            command.arg("url.dll,FileProtocolHandler");
        }
        command
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

fn browser_programs() -> Vec<BrowserProgram> {
    #[cfg(target_os = "macos")]
    {
        vec![BrowserProgram::Open]
    }
    #[cfg(target_os = "windows")]
    {
        vec![BrowserProgram::Rundll32]
    }
    #[cfg(target_os = "linux")]
    {
        if running_under_wsl() {
            vec![
                BrowserProgram::WslView,
                BrowserProgram::Explorer,
                BrowserProgram::XdgOpen,
            ]
        } else {
            vec![BrowserProgram::XdgOpen]
        }
    }
}

#[cfg(target_os = "linux")]
fn running_under_wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some() || std::env::var_os("WSL_INTEROP").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rex_is_used_only_directly_inside_a_rex_terminal() {
        let program = |vars: &[(&str, &str)]| {
            rex_program_from(|name| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.into())
            })
        };
        let block = ("REX_BLOCK", "block:1");
        assert_eq!(program(&[]), None);
        assert_eq!(program(&[("REX_BLOCK", "")]), None);
        assert_eq!(program(&[block, ("TMUX", "/tmp/tmux,1,0")]), None);
        assert_eq!(program(&[block]), Some("rex".into()));
        assert_eq!(
            program(&[block, ("REX_BIN_DIR", "/opt/rex")]),
            Some(PathBuf::from("/opt/rex").join("rex"))
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rex_gets_the_file_and_its_error_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let rex = dir.path().join("rex");
        let script = format!(
            "#!/bin/sh\nprintf '%s|' \"$@\" >> '{}'\ncase \"$2\" in *bad*) echo 'Error: no app is connected' >&2; exit 3;; esac\n",
            log.display()
        );
        std::fs::write(&rex, script).unwrap();
        std::fs::set_permissions(&rex, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut openers = Openers::default();
        for target in ["/tmp/my image.png", "/tmp/bad.png"] {
            openers.open(target.into(), Some(rex.clone()));
            let mut failures = Vec::new();
            for _ in 0..500 {
                failures = openers.failures();
                if openers.running.is_empty() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            let expected: &[&str] = if target.contains("bad") {
                &["Could not open /tmp/bad.png: no app is connected"]
            } else {
                &[]
            };
            assert_eq!(failures, expected);
        }
        assert_eq!(
            std::fs::read_to_string(log).unwrap(),
            "open|/tmp/my image.png|open|/tmp/bad.png|"
        );
    }

    #[allow(dead_code)]
    fn command_parts(command: &StdCommand) -> (String, Vec<String>) {
        (
            command.get_program().to_string_lossy().into_owned(),
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
        )
    }

    #[test]
    #[cfg(windows)]
    fn windows_browser_command_does_not_shell_split_url() {
        let url = "https://example.com/auth?client_id=app";
        let command = BrowserProgram::Rundll32.command(url);
        let (program, args) = command_parts(&command);

        assert_eq!(program, "rundll32");
        assert_eq!(args, vec!["url.dll,FileProtocolHandler", url]);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_wsl_browser_commands_prefer_windows_bridge() {
        let url = "https://example.com/auth?client_id=app";
        let commands = [
            BrowserProgram::WslView.command(url),
            BrowserProgram::Explorer.command(url),
            BrowserProgram::XdgOpen.command(url),
        ];
        let parts = commands.iter().map(command_parts).collect::<Vec<_>>();

        assert_eq!(parts[0], ("wslview".to_string(), vec![url.to_string()]));
        assert_eq!(
            parts[1],
            ("explorer.exe".to_string(), vec![url.to_string()])
        );
        assert_eq!(parts[2], ("xdg-open".to_string(), vec![url.to_string()]));
    }
}
