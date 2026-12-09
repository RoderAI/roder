#[cfg(all(test, unix))]
mod early_return_tests;
#[cfg(all(test, unix))]
mod full_output_tests;
mod process;
mod remote;
#[cfg(test)]
mod remote_tests;
mod session;
#[cfg(test)]
mod tests;
mod unified;

use std::sync::Arc;

use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;

use crate::backend::WorkspaceBackendHandle;
use crate::command_shell::shell_for_context;
use crate::files::{parse, require_nonempty, result};
use crate::registration::ToolRegistrar;
use crate::workspace::Workspace;

use remote::{RemoteExecOptions, normalized_remote_timeout_ms, run_remote_exec};
use session::{
    ExecSessionManager, SpawnOptions, effective_timeout_ms, settle_and_snapshot,
    spawn_exec_session, write_session_stdin,
};
use unified::UnifiedExecTool;

pub(super) const DEFAULT_YIELD_MS: u64 = 1000;
pub(super) const DEFAULT_MAX_OUTPUT_TOKENS: usize = 6000;
pub(super) const MAX_BUFFER_BYTES: usize = 1024 * 1024;
pub(super) const DEADLINE_TIMEOUT_RESERVE_MS: u64 = 30_000;
pub(super) const MIN_DEADLINE_TIMEOUT_MS: u64 = 1_000;
pub(super) const MAX_REMOTE_COMMAND_TIMEOUT_MS: u64 = 600_000;

pub(crate) fn register(
    registrar: &mut ToolRegistrar<'_>,
    workspace: Workspace,
    command_shell: String,
    backend: Option<WorkspaceBackendHandle>,
) -> anyhow::Result<()> {
    let manager = Arc::new(ExecSessionManager::default());
    registrar
        .register(ExecCommandTool {
            workspace: workspace.clone(),
            manager: manager.clone(),
            command_shell: command_shell.clone(),
            backend: backend.clone(),
        })?
        .register(WriteStdinTool {
            manager: manager.clone(),
            backend: backend.clone(),
        })?
        .register(UnifiedExecTool {
            workspace,
            manager,
            command_shell,
            backend,
        })?;
    Ok(())
}

struct ExecCommandTool {
    workspace: Workspace,
    manager: Arc<ExecSessionManager>,
    command_shell: String,
    /// Exec commands can change files behind the search index's back; the
    /// backend is notified after each interaction so the next grep rebuilds.
    backend: Option<WorkspaceBackendHandle>,
}

struct WriteStdinTool {
    manager: Arc<ExecSessionManager>,
    backend: Option<WorkspaceBackendHandle>,
}

#[async_trait::async_trait]
impl ToolExecutor for ExecCommandTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "exec_command".to_string(),
            description: "Runs a command in a PTY-like session, returning output or a session ID for ongoing interaction.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "cmd": {
                        "type": "string",
                        "description": "Shell command to execute."
                    },
                    "workdir": {
                        "type": "string",
                        "description": "Optional working directory to run the command in; defaults to the turn cwd."
                    },
                    "shell": {
                        "type": "string",
                        "description": "Shell binary to launch. Defaults to the configured command shell."
                    },
                    "tty": {
                        "type": "boolean",
                        "description": "Whether to request a TTY-style wrapper for the command."
                    },
                    "yield_time_ms": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Maximum milliseconds to wait for output; returns as soon as the process exits. Default 1000."
                    },
                    "max_output_tokens": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum output tokens to return. Excess output is truncated."
                    },
                    "login": {
                        "type": "boolean",
                        "description": "Whether to run the shell with login semantics. Defaults to true."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Optional wall-clock timeout for the process. Remote runner commands are capped at 600000ms."
                    }
                },
                "required": ["cmd"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        ctx.require_process_runner()?;
        let workspace = Workspace::from_context_or_fallback(&ctx, &self.workspace)?;
        let args = parse::<ExecCommandArgs>(&call)?;
        let command = args.cmd.trim().to_string();
        require_nonempty(&command, "cmd")?;
        let cwd_path = match args.workdir.as_deref() {
            Some(workdir) => workspace.resolve_existing_workdir(workdir)?,
            _ => workspace.root().to_path_buf(),
        };
        let shell = args
            .shell
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| {
                if ctx.handles.remote_workspace.is_some() {
                    "sh".to_string()
                } else {
                    shell_for_context(&ctx, &self.command_shell)
                }
            });
        let login = args.login.unwrap_or(true);
        let tty = args.tty.unwrap_or(false);
        let timeout_ms = effective_timeout_ms(args.timeout_ms, ctx.deadline_remaining_seconds);
        let cwd = if workspace.is_remote() {
            cwd_path.display().to_string()
        } else {
            workspace.display(&cwd_path)
        };

        if let Some(remote) = ctx.handles.remote_workspace.as_ref() {
            anyhow::ensure!(
                !tty,
                "exec_command tty sessions are not supported on a remote runner workspace; use a non-interactive command"
            );
            let timeout_ms = normalized_remote_timeout_ms(timeout_ms);
            let snapshot = run_remote_exec(
                remote.session.clone(),
                RemoteExecOptions {
                    command_id: call.id.clone(),
                    command,
                    cwd_path,
                    cwd,
                    shell,
                    login,
                    timeout_ms,
                    max_output_tokens: args.max_output_tokens,
                },
            )
            .await;
            if let Some(backend) = self.backend.as_ref() {
                backend.note_external_change();
            }
            return Ok(result(
                call,
                snapshot.text,
                snapshot.data,
                snapshot.is_error,
            ));
        }
        let (session_id, session) = spawn_exec_session(
            &self.manager,
            SpawnOptions {
                command,
                cwd_path,
                cwd,
                shell,
                login,
                tty,
                timeout_ms,
            },
        )
        .await?;

        let snapshot = settle_and_snapshot(
            &self.manager,
            session_id,
            &session,
            args.yield_time_ms,
            args.max_output_tokens,
        )
        .await;
        if let Some(backend) = self.backend.as_ref() {
            backend.note_external_change();
        }
        Ok(result(
            call,
            snapshot.text,
            snapshot.data,
            snapshot.is_error,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for WriteStdinTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_stdin".to_string(),
            description:
                "Writes characters to an existing unified exec session and returns recent output."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "session_id": {
                        "type": "integer",
                        "description": "Identifier of the running unified exec session."
                    },
                    "chars": {
                        "type": "string",
                        "description": "Bytes to write to stdin. Omit or pass an empty string to poll."
                    },
                    "yield_time_ms": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Maximum milliseconds to wait for output; returns as soon as the process exits. Default 1000."
                    },
                    "max_output_tokens": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum output tokens to return. Excess output is truncated."
                    }
                },
                "required": ["session_id"],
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
        anyhow::ensure!(
            ctx.handles.remote_workspace.is_none(),
            "write_stdin is not supported on a remote runner workspace; remote exec_command calls are non-interactive"
        );
        let args = parse::<WriteStdinArgs>(&call)?;
        let Some(session) = self
            .manager
            .sessions
            .lock()
            .await
            .get(&args.session_id)
            .cloned()
        else {
            return Ok(result(
                call,
                format!("exec session {} not found", args.session_id),
                json!({
                    "session_id": args.session_id,
                    "status": "not_found"
                }),
                true,
            ));
        };

        write_session_stdin(&session, args.chars.as_deref()).await?;

        let snapshot = settle_and_snapshot(
            &self.manager,
            args.session_id,
            &session,
            args.yield_time_ms,
            args.max_output_tokens,
        )
        .await;
        if let Some(backend) = self.backend.as_ref() {
            backend.note_external_change();
        }
        Ok(result(
            call,
            snapshot.text,
            snapshot.data,
            snapshot.is_error,
        ))
    }
}

#[derive(Deserialize)]
struct ExecCommandArgs {
    cmd: String,
    workdir: Option<String>,
    shell: Option<String>,
    tty: Option<bool>,
    yield_time_ms: Option<u64>,
    max_output_tokens: Option<usize>,
    login: Option<bool>,
    timeout_ms: Option<u64>,
}

#[derive(Deserialize)]
struct WriteStdinArgs {
    session_id: u64,
    chars: Option<String>,
    yield_time_ms: Option<u64>,
    max_output_tokens: Option<usize>,
}
