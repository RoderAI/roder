use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::{ChildStdin, Command};
use tokio::sync::{Mutex, Notify};

use crate::command_shell::{command_args_for_shell, detach_controlling_terminal};
use crate::exec_output::{format_exec_output, truncate_output};

use super::process::{spawn_output_reader, spawn_waiter};
use super::{
    DEADLINE_TIMEOUT_RESERVE_MS, DEFAULT_MAX_OUTPUT_TOKENS, DEFAULT_YIELD_MS,
    MIN_DEADLINE_TIMEOUT_MS,
};

#[derive(Debug, Default)]
pub(super) struct ExecSessionManager {
    next_id: AtomicU64,
    pub(super) sessions: Mutex<BTreeMap<u64, Arc<ExecSession>>>,
}

#[derive(Debug)]
pub(super) struct ExecSession {
    command: String,
    cwd: String,
    shell: String,
    started: Instant,
    effective_timeout_ms: Option<u64>,
    stdin: Mutex<Option<ChildStdin>>,
    pub(super) output: Mutex<String>,
    pub(super) cursor: Mutex<usize>,
    pub(super) exit: Mutex<Option<ExecExit>>,
    pub(super) exit_notify: Notify,
    tty: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ExecExit {
    pub(super) exit_code: i32,
    pub(super) timed_out: bool,
}

/// Options for spawning a new [`ExecSession`], shared by `exec_command` and
/// `unified_exec`.
pub(super) struct SpawnOptions {
    pub(super) command: String,
    pub(super) cwd_path: PathBuf,
    pub(super) cwd: String,
    pub(super) shell: String,
    pub(super) login: bool,
    pub(super) tty: bool,
    pub(super) timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum SnapshotMode {
    SinceLastRead,
}

pub(super) struct ExecSnapshot {
    pub(super) text: String,
    pub(super) data: serde_json::Value,
    pub(super) is_error: bool,
}

impl ExecSessionManager {
    fn next_session_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl ExecSession {
    async fn snapshot(
        &self,
        session_id: Option<u64>,
        max_output_tokens: Option<usize>,
        mode: SnapshotMode,
    ) -> ExecSnapshot {
        let exit = *self.exit.lock().await;
        let status = status_for(exit);
        let is_error = exit.is_some_and(|exit| exit.exit_code != 0 || exit.timed_out);
        let full_output = self.output.lock().await.clone();
        let output = match mode {
            SnapshotMode::SinceLastRead => {
                let mut cursor = self.cursor.lock().await;
                let start = (*cursor).min(full_output.len());
                let chunk = full_output[start..].to_string();
                *cursor = full_output.len();
                chunk
            }
        };
        let output = if output.is_empty() && exit.is_some() {
            "(no output)".to_string()
        } else {
            truncate_output(&output, max_output_tokens, DEFAULT_MAX_OUTPUT_TOKENS)
        };
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let exit_code = exit.map(|exit| exit.exit_code);
        let timed_out = exit.is_some_and(|exit| exit.timed_out);
        let text = format_exec_output(exit_code, status, elapsed_ms, session_id, &output);
        ExecSnapshot {
            text,
            data: json!({
                "command": self.command,
                "cwd": self.cwd,
                "shell": self.shell,
                "session_id": session_id,
                "aggregated_output": output,
                "exit_code": exit_code,
                "duration_ms": elapsed_ms,
                "effective_timeout_ms": self.effective_timeout_ms,
                "status": status,
                "timed_out": timed_out,
                "tty": self.tty,
            }),
            is_error,
        }
    }
}

/// Spawns a command as a new tracked session and registers it with `manager`.
pub(super) async fn spawn_exec_session(
    manager: &ExecSessionManager,
    opts: SpawnOptions,
) -> anyhow::Result<(u64, Arc<ExecSession>)> {
    let session_id = manager.next_session_id();
    let mut child = build_command(&opts.shell, &opts.command, opts.login, opts.tty)
        .current_dir(&opts.cwd_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let session = Arc::new(ExecSession {
        command: opts.command,
        cwd: opts.cwd,
        shell: opts.shell,
        started: Instant::now(),
        effective_timeout_ms: opts.timeout_ms,
        stdin: Mutex::new(stdin),
        output: Mutex::new(String::new()),
        cursor: Mutex::new(0),
        exit: Mutex::new(None),
        exit_notify: Notify::new(),
        tty: opts.tty,
    });

    if let Some(stdout) = stdout {
        spawn_output_reader(stdout, session.clone());
    }
    if let Some(stderr) = stderr {
        spawn_output_reader(stderr, session.clone());
    }
    spawn_waiter(child, session.clone(), opts.timeout_ms);
    manager
        .sessions
        .lock()
        .await
        .insert(session_id, session.clone());

    Ok((session_id, session))
}

/// Writes `chars` to a session's stdin, if any non-empty input was given.
/// Shared by `write_stdin` and `unified_exec`.
pub(super) async fn write_session_stdin(
    session: &ExecSession,
    chars: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(chars) = chars
        && !chars.is_empty()
    {
        let mut stdin = session.stdin.lock().await;
        if let Some(stdin) = stdin.as_mut() {
            stdin.write_all(chars.as_bytes()).await?;
            stdin.flush().await?;
        }
    }
    Ok(())
}

/// Waits for output, takes a snapshot since the last read, and evicts the
/// session from `manager` if it has completed. Shared by all three exec
/// tools.
pub(super) async fn settle_and_snapshot(
    manager: &ExecSessionManager,
    session_id: u64,
    session: &ExecSession,
    yield_time_ms: Option<u64>,
    max_output_tokens: Option<usize>,
) -> ExecSnapshot {
    sleep_for(yield_time_ms).await;
    settle_completed_exit(session).await;
    let completed = session.exit.lock().await.is_some();
    let snapshot = session
        .snapshot(
            Some(session_id),
            max_output_tokens,
            SnapshotMode::SinceLastRead,
        )
        .await;
    if completed {
        manager.sessions.lock().await.remove(&session_id);
    }
    snapshot
}

fn build_command(shell: &str, command: &str, login: bool, tty: bool) -> Command {
    let mut cmd = if tty && cfg!(target_os = "macos") {
        let mut cmd = Command::new("script");
        cmd.arg("-q").arg("/dev/null").arg(shell);
        cmd
    } else {
        Command::new(shell)
    };
    cmd.args(command_args_for_shell(shell, command, login));
    detach_controlling_terminal(&mut cmd);
    cmd.kill_on_drop(true);
    cmd
}

pub(super) fn effective_timeout_ms(
    requested_timeout_ms: Option<u64>,
    deadline_remaining_seconds: Option<u64>,
) -> Option<u64> {
    let deadline_timeout = deadline_remaining_seconds.map(|seconds| {
        seconds
            .saturating_mul(1000)
            .saturating_sub(DEADLINE_TIMEOUT_RESERVE_MS)
            .max(MIN_DEADLINE_TIMEOUT_MS)
    });
    match (requested_timeout_ms, deadline_timeout) {
        (Some(requested), Some(deadline)) => Some(requested.min(deadline)),
        (Some(requested), None) => Some(requested),
        (None, Some(deadline)) => Some(deadline),
        (None, None) => None,
    }
}

pub(super) fn exit_from_status(
    status: std::io::Result<std::process::ExitStatus>,
    timed_out: bool,
) -> ExecExit {
    let exit_code = status
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(if timed_out { -1 } else { 1 });
    ExecExit {
        exit_code,
        timed_out,
    }
}

fn status_for(exit: Option<ExecExit>) -> &'static str {
    match exit {
        None => "running",
        Some(exit) if exit.timed_out => "timed_out",
        Some(exit) if exit.exit_code == 0 => "completed",
        Some(_) => "failed",
    }
}

async fn sleep_for(yield_time_ms: Option<u64>) {
    let millis = yield_time_ms.unwrap_or(DEFAULT_YIELD_MS);
    if millis > 0 {
        tokio::time::sleep(Duration::from_millis(millis)).await;
    }
}

async fn settle_completed_exit(session: &ExecSession) {
    if session.exit.lock().await.is_some() {
        tokio::task::yield_now().await;
        return;
    }
    let _ = tokio::time::timeout(Duration::from_millis(250), session.exit_notify.notified()).await;
    tokio::task::yield_now().await;
}
