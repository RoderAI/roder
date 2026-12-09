#[cfg(all(test, unix))]
mod exit_and_timeout_tests;
mod local;
#[cfg(test)]
mod tests;

use std::time::Instant;

use roder_api::remote_runner::RunnerCommandRequest;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;
use tokio::process::Command;

use crate::backend::WorkspaceBackendHandle;
use crate::command_shell::{
    command_args_for_shell, detach_controlling_terminal, shell_for_context,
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
            description: "Run a shell command in the workspace and return aggregated output. \
                Returns when the command's process exits; output that background jobs write \
                more than 200 ms after that is not captured. On timeout the command and \
                everything it started are killed and the output captured so far is returned."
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
        let raw_requested_timeout = args.timeout_seconds;
        let requested_timeout = raw_requested_timeout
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
        let (exit_code, aggregated_output, timed_out) =
            if let Some(remote) = ctx.handles.remote_workspace.as_ref() {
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
                match local::run_local(process, std::time::Duration::from_secs(timeout)).await {
                    Ok(output) => (
                        output.exit_code,
                        aggregate_output(&output.stdout, &output.stderr),
                        output.timed_out,
                    ),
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
        let timeout_line =
            timeout_line(raw_requested_timeout, requested_timeout, timeout, timed_out);
        let text = format_shell_output(
            exit_code,
            duration_ms,
            timeout_line.as_deref(),
            &aggregated_output,
        );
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

fn format_shell_output(
    exit_code: i32,
    duration_ms: u64,
    timeout_line: Option<&str>,
    output: &str,
) -> String {
    let timeout_line = timeout_line
        .map(|line| format!("Timeout: {line}\n"))
        .unwrap_or_default();
    format!(
        "Exit code: {exit_code}\nWall time: {:.3} seconds\n{timeout_line}Output:\n{output}",
        duration_ms as f64 / 1000.0
    )
}

/// The model-visible timeout state, present only when the call timed out or
/// ran under a different timeout than it asked for (clamped to the maximum or
/// shortened by the turn deadline). Completed calls under the requested
/// timeout return `None` so their text is unchanged.
fn timeout_line(
    raw_requested: Option<u64>,
    clamped_requested: u64,
    effective: u64,
    timed_out: bool,
) -> Option<String> {
    let requested = raw_requested.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    let mut reasons = Vec::new();
    if requested != clamped_requested {
        reasons.push(if requested > MAX_TIMEOUT_SECONDS {
            format!("max {MAX_TIMEOUT_SECONDS} s")
        } else {
            "min 1 s".to_string()
        });
    }
    if effective < clamped_requested {
        reasons.push("limited by turn deadline".to_string());
    }
    if !timed_out && reasons.is_empty() {
        return None;
    }
    let origin = if raw_requested.is_some() {
        "requested"
    } else {
        "default"
    };
    let mut detail = format!("{origin} {requested} s");
    for reason in reasons {
        detail.push_str("; ");
        detail.push_str(&reason);
    }
    Some(if timed_out {
        format!("killed after {effective} s ({detail})")
    } else {
        format!("{effective} s ({detail})")
    })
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
