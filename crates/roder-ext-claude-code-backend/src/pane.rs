use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use anyhow::{Context, ensure};
use roder_api::backend::{BackendTerminalCursor, BackendTerminalFrame, BackendTerminalInput};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

const PANE: &str = "%0";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_INPUT_BYTES: usize = 256 * 1024;

pub(crate) struct Pane {
    tmux: PathBuf,
    dir: TempDir,
    guard: Child,
    stopped: bool,
}

impl Pane {
    pub async fn start(
        claude: &Path,
        cwd: &Path,
        model: &str,
        mode: &str,
        session: (&str, &str),
        settings: &str,
    ) -> anyhow::Result<Self> {
        let tmux =
            which::which("tmux").context("Claude Code terminal backend requires tmux on PATH")?;
        let dir = tempfile::Builder::new().prefix("roder-claude-").tempdir()?;
        let guard = start_exit_guard(&tmux, &dir.path().join("s"))?;
        let pane = Self {
            tmux,
            dir,
            guard,
            stopped: false,
        };
        let config = pane.dir.path().join("tmux.conf");
        tokio::fs::write(
            &config,
            "set -g remain-on-exit on\nset -g focus-events on\n",
        )
        .await?;
        let mut cmd = pane.command();
        cmd.args(["-f"]).arg(config)
            .args(["new-session", "-d", "-s", "claude", "-x", "100", "-y", "32", "--"])
            // Keep caller-controlled values out of tmux command parsing.
            .args(["sh", "-c", concat!(
                "exec \"$RODER_CLAUDE_TERMINAL_BIN\" \"--model=$RODER_CLAUDE_TERMINAL_MODEL\" ",
                "\"--permission-mode=$RODER_CLAUDE_TERMINAL_MODE\" \"$RODER_CLAUDE_TERMINAL_SESSION_FLAG\" ",
                "\"$RODER_CLAUDE_TERMINAL_SESSION_ID\" --settings \"$RODER_CLAUDE_TERMINAL_SETTINGS\"",
            )])
            .env("RODER_CLAUDE_TERMINAL_BIN", claude)
            .env("RODER_CLAUDE_TERMINAL_MODEL", model)
            .env("RODER_CLAUDE_TERMINAL_MODE", mode)
            .env("RODER_CLAUDE_TERMINAL_SESSION_FLAG", session.0)
            .env("RODER_CLAUDE_TERMINAL_SESSION_ID", session.1)
            .env("RODER_CLAUDE_TERMINAL_SETTINGS", settings)
            .current_dir(cwd)
            .env("RODER_CLAUDE_TERMINAL_STATE", pane.dir.path());
        checked(run(cmd).await?, "start")?;
        Ok(pane)
    }

    pub fn state_dir(&self) -> &Path {
        self.dir.path()
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("s")
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.tmux);
        cmd.arg("-S")
            .arg(self.socket())
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .kill_on_drop(true);
        cmd
    }

    async fn call(&self, args: &[&str]) -> anyhow::Result<Output> {
        let mut cmd = self.command();
        cmd.args(args);
        run(cmd).await
    }

    pub async fn frame(&self) -> anyhow::Result<BackendTerminalFrame> {
        let output = self.call(&[
            "capture-pane", "-p", "-t", PANE, ";", "display-message", "-p", "-t", PANE,
            "#{pane_width},#{pane_height},#{cursor_x},#{cursor_y},#{pane_dead},#{pane_dead_status}",
        ]).await?;
        parse_frame(&checked(output, "capture")?.stdout)
    }

    pub async fn resize(&self, columns: u16, rows: u16) -> anyhow::Result<()> {
        ensure!(
            (20..=400).contains(&columns) && (8..=200).contains(&rows),
            "terminal size must be 20–400 columns by 8–200 rows"
        );
        checked(
            self.call(&[
                "resize-window",
                "-t",
                "claude:0",
                "-x",
                &columns.to_string(),
                "-y",
                &rows.to_string(),
            ])
            .await?,
            "resize",
        )?;
        Ok(())
    }

    pub async fn input(&self, input: BackendTerminalInput) -> anyhow::Result<()> {
        match input {
            BackendTerminalInput::Text { text } => self.paste(&text, false).await?,
            BackendTerminalInput::Paste { text } => self.paste(&text, true).await?,
            BackendTerminalInput::Key { key } => self.key(&key).await?,
        }
        Ok(())
    }

    pub async fn submit(&self, text: &str) -> anyhow::Result<()> {
        self.paste(text, true).await?;
        self.key("Enter").await
    }

    pub async fn key(&self, key: &str) -> anyhow::Result<()> {
        ensure!(valid_key(key), "unsupported terminal key {key:?}");
        checked(
            self.call(&["send-keys", "-t", PANE, "--", key]).await?,
            "send key",
        )?;
        Ok(())
    }

    async fn paste(&self, text: &str, bracketed: bool) -> anyhow::Result<()> {
        validate_text(text, bracketed)?;
        if text.is_empty() {
            return Ok(());
        }
        let mut command = self.command();
        command.args([
            "load-buffer",
            "-b",
            "roder-input",
            "-",
            ";",
            "paste-buffer",
            "-d",
            "-r",
            "-b",
            "roder-input",
            "-t",
            PANE,
        ]);
        if bracketed {
            command.arg("-p");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        tokio::time::timeout(COMMAND_TIMEOUT, async {
            child
                .stdin
                .take()
                .context("missing tmux stdin")?
                .write_all(text.as_bytes())
                .await?;
            checked(child.wait_with_output().await?, "paste")?;
            anyhow::Ok(())
        })
        .await
        .context("tmux paste timed out")??;
        Ok(())
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        let output = self.call(&["kill-server"]).await?;
        if self.socket().exists() {
            checked(output, "stop")?;
        }
        self.stopped = true;
        drop(self.guard.stdin.take());
        tokio::time::timeout(COMMAND_TIMEOUT, self.guard.wait())
            .await
            .context("tmux exit guard timed out")??;
        Ok(())
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if !self.stopped && self.socket().exists() {
            let _ = std::process::Command::new(&self.tmux)
                .arg("-S")
                .arg(self.socket())
                .arg("kill-server")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// The pipe closes when Roder dies, even when Rust destructors cannot run.
fn start_exit_guard(tmux: &Path, socket: &Path) -> anyhow::Result<Child> {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(r#"
            IFS= read -r unused || :
            "$1" -S "$2" kill-server
            state="${2%/*}"
            for file in "$2" "$state/tmux.conf" "$state/session.json" "$state/prompt.json" "$state/stop.json"; do
                unlink "$file" 2>/dev/null || :
            done
            rmdir "$state" 2>/dev/null || :
        "#)
        .arg("roder-claude-exit-guard")
        .arg(tmux)
        .arg(socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    command.process_group(0);
    command.spawn().context("start the tmux exit guard")
}

async fn run(mut command: Command) -> anyhow::Result<Output> {
    tokio::time::timeout(COMMAND_TIMEOUT, command.output())
        .await
        .context("tmux command timed out")?
        .context("run tmux")
}

fn checked(output: Output, operation: &str) -> anyhow::Result<Output> {
    ensure!(
        output.status.success(),
        "tmux {operation} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output)
}

fn parse_frame(bytes: &[u8]) -> anyhow::Result<BackendTerminalFrame> {
    let output = String::from_utf8_lossy(bytes);
    let (screen, metadata) = output
        .strip_suffix('\n')
        .unwrap_or(&output)
        .rsplit_once('\n')
        .context("missing tmux pane metadata")?;
    let fields = metadata.split(',').collect::<Vec<_>>();
    let [columns, rows, x, y, dead, status] = fields.as_slice() else {
        anyhow::bail!("invalid tmux pane metadata");
    };
    let closed = *dead == "1";
    Ok(BackendTerminalFrame {
        columns: columns.parse()?,
        rows: rows.parse()?,
        lines: screen.split('\n').map(str::to_owned).collect(),
        cursor: if closed {
            None
        } else {
            Some(BackendTerminalCursor {
                column: x.parse()?,
                row: y.parse()?,
            })
        },
        closed,
        ready_for_turn: false,
        exit_code: status.parse().ok(),
    })
}

pub(crate) fn validate_text(text: &str, multiline: bool) -> anyhow::Result<()> {
    ensure!(
        text.len() <= MAX_INPUT_BYTES,
        "terminal input exceeds {MAX_INPUT_BYTES} bytes"
    );
    ensure!(
        !text
            .chars()
            .any(|ch| ch.is_control() && !(multiline && matches!(ch, '\n' | '\t'))),
        "terminal text contains control characters; use terminal keys for controls"
    );
    Ok(())
}

fn valid_key(mut key: &str) -> bool {
    for modifier in ["C-", "M-", "S-"] {
        if let Some(rest) = key.strip_prefix(modifier) {
            key = rest;
        }
    }
    matches!(
        key,
        "Enter"
            | "Escape"
            | "BSpace"
            | "Tab"
            | "BTab"
            | "Up"
            | "Down"
            | "Left"
            | "Right"
            | "Home"
            | "End"
            | "PPage"
            | "NPage"
            | "Insert"
            | "Delete"
            | "Space"
    ) || matches!(
        key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()),
        Some(1..=12)
    ) || (key.len() == 1 && key.as_bytes()[0].is_ascii_graphic() && key != ";")
}

pub(crate) fn executable(cli_path: Option<&OsStr>) -> anyhow::Result<PathBuf> {
    which::which(cli_path.unwrap_or_else(|| OsStr::new("claude")))
        .context("Claude Code terminal backend requires the authenticated claude CLI")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_key_tokens_can_reach_tmux() {
        for key in [
            "Enter",
            "C-c",
            "C-S-Left",
            "M-Backspace",
            ";",
            "Enter ; kill-server",
            "--",
        ] {
            assert_eq!(
                valid_key(key),
                matches!(key, "Enter" | "C-c" | "C-S-Left"),
                "{key}"
            );
        }
        assert!(validate_text("first\nsecond", true).is_ok());
        assert!(validate_text("first\nsecond", false).is_err());
        assert!(validate_text("first\x1b[201~second", true).is_err());
    }
}
