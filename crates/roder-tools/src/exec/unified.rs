use std::sync::Arc;

use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;

use crate::backend::WorkspaceBackendHandle;
use crate::command_shell::shell_for_context;
use crate::files::{parse, require_nonempty, result};
use crate::workspace::Workspace;

use super::session::{
    ExecSessionManager, SpawnOptions, effective_timeout_ms, settle_and_snapshot,
    spawn_exec_session, write_session_stdin,
};

/// Codex-shaped single-tool wrapper over [`ExecSessionManager`]: omitting
/// `session_id` starts a new session, passing one writes to an existing
/// session's stdin. Reuses the same session bookkeeping as `exec_command` and
/// `write_stdin` so all three tools observe and drive the same sessions.
pub(super) struct UnifiedExecTool {
    pub(super) workspace: Workspace,
    pub(super) manager: Arc<ExecSessionManager>,
    pub(super) command_shell: String,
    pub(super) backend: Option<WorkspaceBackendHandle>,
}

#[async_trait::async_trait]
impl ToolExecutor for UnifiedExecTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "unified_exec".to_string(),
            description: "Runs shell commands in persistent sessions. Omit session_id to start a \
                new session running `input` as a shell command; pass the session_id returned by an \
                earlier call to send more input (e.g. a reply, or Ctrl-C as \"\\u0003\") to that \
                still-running command, or empty input to poll it without writing. Returns output \
                collected until the process exits or timeout_ms elapses, plus the session ID if \
                the command is still running."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "input": {
                        "type": "string",
                        "description": "Shell command to start a new session, or characters to write to stdin of an existing session. May be empty when session_id is given (poll without writing)."
                    },
                    "session_id": {
                        "type": ["string", "integer"],
                        "description": "Identifier of a running session to write to, as returned by an earlier call. Omit to start a new session."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum milliseconds to wait for output; returns as soon as the process exits. Default 1000. The session keeps running past the timeout if it has not exited."
                    }
                },
                "required": ["input"],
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
            "unified_exec interactive sessions are not supported on a remote runner workspace; use exec_command for a one-shot command"
        );
        let args = parse::<UnifiedExecArgs>(&call)?;
        let session_id = match parse_session_id(args.session_id.as_ref()) {
            Ok(session_id) => session_id,
            Err(message) => {
                return Ok(result(
                    call,
                    message,
                    json!({ "status": "invalid_session_id" }),
                    true,
                ));
            }
        };

        let (session_id, session) = match session_id {
            Some(session_id) => {
                let Some(session) = self.manager.sessions.lock().await.get(&session_id).cloned()
                else {
                    return Ok(result(
                        call,
                        format!("unified exec session {session_id} not found"),
                        json!({
                            "session_id": session_id.to_string(),
                            "status": "not_found"
                        }),
                        true,
                    ));
                };
                // Empty input polls the session; write_session_stdin skips it.
                write_session_stdin(&session, Some(args.input.as_str())).await?;
                (session_id, session)
            }
            None => {
                ctx.require_workspace()?;
                let workspace = Workspace::local_from_context_or_fallback(
                    &ctx,
                    &self.workspace,
                    "unified_exec",
                )?;
                let command = args.input.trim().to_string();
                require_nonempty(&command, "input")?;
                let cwd_path = workspace.root().to_path_buf();
                let cwd = workspace.display(&cwd_path);
                let shell = shell_for_context(&ctx, &self.command_shell);
                // unified_exec's timeout_ms bounds how long we wait for output,
                // not the process lifetime (Codex leaves the session running past
                // it); only the turn deadline can force-kill the process here.
                let timeout_ms = effective_timeout_ms(None, ctx.deadline_remaining_seconds);
                spawn_exec_session(
                    &self.manager,
                    SpawnOptions {
                        command,
                        cwd_path,
                        cwd,
                        shell,
                        login: true,
                        tty: false,
                        timeout_ms,
                    },
                )
                .await?
            }
        };

        let snapshot =
            settle_and_snapshot(&self.manager, session_id, &session, args.timeout_ms, None).await;
        if let Some(backend) = self.backend.as_ref() {
            backend.note_external_change();
        }
        let mut data = snapshot.data;
        // Codex's unified_exec returns session_id as a string on the wire, and
        // gpt-5.5 is RL-trained to echo that shape back in the next call.
        if let Some(session_id) = data.get_mut("session_id")
            && !session_id.is_null()
        {
            *session_id = json!(session_id.to_string().trim_matches('"'));
        }
        Ok(result(call, snapshot.text, data, snapshot.is_error))
    }
}

#[derive(Deserialize)]
struct UnifiedExecArgs {
    input: String,
    session_id: Option<serde_json::Value>,
    timeout_ms: Option<u64>,
}

/// Accepts `session_id` as either a JSON string or integer, matching Codex's
/// wire shape (string) while staying tolerant of a plain integer. Returns a
/// clear error message for anything that isn't a valid non-negative integer.
fn parse_session_id(value: Option<&serde_json::Value>) -> Result<Option<u64>, String> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => number
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("session_id must be a non-negative integer, got {number}")),
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            trimmed
                .parse::<u64>()
                .map(Some)
                .map_err(|_| format!("session_id must be numeric, got {text:?}"))
        }
        Some(other) => Err(format!(
            "session_id must be a string or integer, got {other}"
        )),
    }
}
