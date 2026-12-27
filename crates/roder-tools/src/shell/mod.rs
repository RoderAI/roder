#[cfg(test)]
mod tests;

use std::time::Instant;

use roder_api::remote_runner::RunnerCommandRequest;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::backend::WorkspaceBackendHandle;
use crate::command_shell::{
    ProcessGroupKillOnDrop, command_args_for_shell, detach_controlling_terminal, shell_for_context,
};
use crate::files::{parse, require_nonempty, result};
use crate::registration::ToolRegistrar;
use crate::remote_cancel::RemoteCancelOnDrop;
use crate::workspace::Workspace;

const DEFAULT_TIMEOUT_SECONDS: u64 = 120;
const MAX_TIMEOUT_SECONDS: u64 = 600;
const DEADLINE_TIMEOUT_RESERVE_SECONDS: u64 = 30;
const MIN_DEADLINE_TIMEOUT_SECONDS: u64 = 1;

pub(crate) fn register(
    registrar: &mut ToolRegistrar<'_>,
    workspace: Workspace,
    command_shell: String,
    backend: Option<WorkspaceBackendHandle>,
) -> anyhow::Result<()> {
    registrar.register(ShellTool {
        workspace,
        command_shell,
        backend,
    })?;
    Ok(())
}

struct ShellTool {
    workspace: Workspace,
    command_shell: String,
    /// Shell commands can create or modify files behind the search index's
    /// back; the backend is notified after every command so the next grep
    /// rebuilds instead of missing new files.
    backend: Option<WorkspaceBackendHandle>,
}

#[async_trait::async_trait]
impl ToolExecutor for ShellTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "shell".to_string(),
            description: "Run a shell command in the workspace and return aggregated output."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "Shell command string evaluated by the user's configured shell."
                    },
                    "workdir": {
                        "type": "string",
                        "description": "Optional working directory. Relative paths resolve from the workspace root. Defaults to the workspace root."
                    },
                    "timeout_seconds": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 600,
                        "default": DEFAULT_TIMEOUT_SECONDS
                    }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_process_runner()?;
        let workspace = Workspace::from_context_or_fallback(&ctx, &self.workspace)?;
        let args = parse::<ShellArgs>(&call)?;
        let command = args.command.trim().to_string();
        require_nonempty(&command, "command")?;

        let cwd = match args.workdir.as_deref() {
            Some(workdir) => workspace.resolve_existing_workdir(workdir)?,
            _ => workspace.root().to_path_buf(),
        };
        let requested_timeout = args
            .timeout_seconds
            .unwrap_or(DEFAULT_TIMEOUT_SECONDS)
            .clamp(1, MAX_TIMEOUT_SECONDS);
        let timeout = effective_timeout_seconds(requested_timeout, ctx.deadline_remaining_seconds);
        /*
         * Runner-bound threads execute through the remote session; `sh -lc` is
         * used instead of the locally configured shell because the local shell
         * need not exist on the runner.
         */
        let shell = match ctx.handles.remote_workspace.as_ref() {
            Some(_) => "sh".to_string(),
            None => shell_for_context(&ctx, &self.command_shell),
        };
        let started = Instant::now();
        let (exit_code, aggregated_output, timed_out) = if let Some(remote) =
            ctx.handles.remote_workspace.as_ref()
        {
            let mut cancel_on_drop =
                RemoteCancelOnDrop::new(remote.session.clone(), call.id.clone());
            let request = RunnerCommandRequest {
                command_id: call.id.clone(),
                program: shell.clone(),
                args: vec!["-lc".to_string(), command.clone()],
                cwd: Some(cwd.clone()),
                env: Vec::new(),
                timeout_ms: Some(timeout.saturating_mul(1000)),
            };
            let output = tokio::time::timeout(
                std::time::Duration::from_secs(timeout),
                remote.session.run_command(request),
            )
            .await;
            if output.is_ok() {
                cancel_on_drop.disarm();
            }
            match output {
                Ok(Ok(output)) => (
                    output.exit_code.unwrap_or(-1),
                    aggregate_output(output.stdout.as_bytes(), output.stderr.as_bytes()),
                    false,
                ),
                Ok(Err(err)) => (-1, format!("execution error: {err:?}"), false),
                Err(_) => (
                    -1,
                    format!("command timed out after {timeout} seconds"),
                    true,
                ),
            }
        } else {
            let mut process = Command::new(&shell);
            process.args(command_args_for_shell(&shell, &command, true));
            process.current_dir(&cwd).kill_on_drop(true);
            detach_controlling_terminal(&mut process);
            let output =
                output_killing_group(process, std::time::Duration::from_secs(timeout)).await;
            match output {
                Ok(output) => {
                    let text = aggregate_output(&output.stdout, &output.stderr);
                    match output.status {
                        Some(status) => (status.code().unwrap_or(-1), text, false),
                        None => (
                            -1,
                            format!(
                                "command timed out after {timeout} seconds; output before the timeout:\n{text}"
                            ),
                            true,
                        ),
                    }
                }
                Err(err) => (-1, format!("execution error: {err:?}"), false),
            }
        };
        if let Some(backend) = self.backend.as_ref() {
            backend.note_external_change();
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        let status = if timed_out {
            "timed_out"
        } else if exit_code == 0 {
            "completed"
        } else {
            "failed"
        };
        let text = format_shell_output(exit_code, duration_ms, &aggregated_output);
        let data = json!({
            "command": command,
            "cwd": self.workspace.display(&cwd),
            "shell": shell,
            "aggregated_output": aggregated_output,
            "exit_code": exit_code,
            "duration_ms": duration_ms,
            "requested_timeout_seconds": requested_timeout,
            "effective_timeout_seconds": timeout,
            "status": status,
            "timed_out": timed_out,
        });

        Ok(result(call, text, data, status != "completed"))
    }
}

#[derive(Deserialize)]
struct ShellArgs {
    command: String,
    workdir: Option<String>,
    timeout_seconds: Option<u64>,
}

struct CommandOutput {
    /// `None` when the command was killed at the timeout.
    status: Option<std::process::ExitStatus>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// `Command::output` under a timeout that keeps what was printed before it and,
/// unlike dropping the child, also takes down everything the command started.
/// The tool child runs in its own session, so `kill_on_drop` alone would only
/// kill the shell.
async fn output_killing_group(
    mut process: Command,
    timeout: std::time::Duration,
) -> std::io::Result<CommandOutput> {
    process
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = process.spawn()?;
    let mut kill_group = ProcessGroupKillOnDrop::new(child.id());
    let (stdout_pipe, stderr_pipe) = (child.stdout.take(), child.stderr.take());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let finished = tokio::time::timeout(timeout, async {
        tokio::try_join!(
            child.wait(),
            read_all(stdout_pipe, &mut stdout),
            read_all(stderr_pipe, &mut stderr),
        )
    })
    .await;
    let status = match finished {
        Ok(result) => {
            kill_group.disarm();
            Some(result?.0)
        }
        Err(_) => None,
    };
    Ok(CommandOutput {
        status,
        stdout,
        stderr,
    })
}

/// Reads to the end. `read_buf` is cancel safe, so `output` holds everything
/// read so far if the timeout drops this future.
async fn read_all(
    pipe: Option<impl AsyncRead + Unpin>,
    output: &mut Vec<u8>,
) -> std::io::Result<()> {
    if let Some(mut pipe) = pipe {
        while pipe.read_buf(output).await? > 0 {}
    }
    Ok(())
}

fn aggregate_output(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::new();
    if !stdout.is_empty() {
        text.push_str(&String::from_utf8_lossy(stdout));
    }
    if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(stderr));
    }
    let text = text.trim_end();
    if text.is_empty() {
        "(no output)".to_string()
    } else {
        text.to_string()
    }
}

fn format_shell_output(exit_code: i32, duration_ms: u64, output: &str) -> String {
    format!(
        "Exit code: {exit_code}\nWall time: {:.3} seconds\nOutput:\n{output}",
        duration_ms as f64 / 1000.0
    )
}

fn effective_timeout_seconds(
    requested_timeout_seconds: u64,
    deadline_remaining_seconds: Option<u64>,
) -> u64 {
    let deadline_timeout = deadline_remaining_seconds.map(|seconds| {
        seconds
            .saturating_sub(DEADLINE_TIMEOUT_RESERVE_SECONDS)
            .max(MIN_DEADLINE_TIMEOUT_SECONDS)
    });
    match deadline_timeout {
        Some(deadline) => requested_timeout_seconds.min(deadline),
        None => requested_timeout_seconds,
    }
}
