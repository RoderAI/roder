use std::time::Duration;

use roder_api::events::{HookRunRecorded, RoderEvent, ThreadId, TurnId};
use roder_api::tools::ToolCall;
use serde_json::Value;
use time::OffsetDateTime;
use tokio::process::Command;

use crate::runtime::Runtime;

use super::{
    DEFAULT_DENIAL_REASON, DEFAULT_TIMEOUT_SECONDS, HookHandler, expand_input, expand_string,
    truncate,
};

pub(super) struct HookOutcome {
    pub(super) denial: Option<String>,
    pub(super) updated_input: Option<Value>,
}

pub(super) async fn run_handler(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    call: &ToolCall,
    event: &str,
    handler: &HookHandler,
    payload: &Value,
) -> HookOutcome {
    let (handler_type, detail, context_limit, status_override, output) = match handler {
        HookHandler::Command {
            command,
            command_windows,
            timeout_seconds,
            status_message,
            asynchronous,
            additional_context_limit,
        } => {
            let command = if cfg!(windows) {
                command_windows.as_deref().unwrap_or(command)
            } else {
                command.as_str()
            };
            let output =
                run_command_handler(command, *timeout_seconds, *asynchronous, payload).await;
            (
                "command",
                status_message
                    .clone()
                    .unwrap_or_else(|| command.to_string()),
                *additional_context_limit,
                None,
                output,
            )
        }
        HookHandler::McpTool {
            server,
            tool,
            input,
            timeout_seconds,
            status_message,
        } => {
            let tool_name = format!("mcp__{server}__{tool}");
            let input = expand_input(&Value::Object(input.clone()), payload);
            let result = tokio::time::timeout(
                Duration::from_secs(timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS)),
                runtime.execute_workflow_tool(thread_id.clone(), &tool_name, input),
            )
            .await;
            let output = match result {
                Ok(Ok(result)) if !result.is_error => Ok(result.text),
                Ok(Ok(result)) => Err(result.text),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err("hook timed out".to_string()),
            };
            (
                "mcp_tool",
                status_message.clone().unwrap_or(tool_name),
                None,
                None,
                output,
            )
        }
        HookHandler::Prompt { prompt } => {
            let output = prompt
                .as_ref()
                .map(|prompt| expand_string(prompt, payload))
                .ok_or_else(|| "Codex-compatible prompt handler has no prompt text".to_string());
            (
                "prompt",
                "prompt hook".to_string(),
                None,
                Some("skipped"),
                output,
            )
        }
        HookHandler::Agent { prompt } => {
            let output = prompt
                .as_ref()
                .map(|prompt| expand_string(prompt, payload))
                .ok_or_else(|| "Codex-compatible agent handler has no prompt text".to_string());
            (
                "agent",
                "agent hook".to_string(),
                None,
                Some("skipped"),
                output,
            )
        }
    };
    let (status, text) = match output {
        Ok(text) => (status_override.unwrap_or("success"), text),
        Err(error) => ("failed", error),
    };
    // Only a handler that actually ran can answer the permission contract; a
    // skipped prompt/agent handler must never be read as a decision.
    let (denial, updated_input) = if status_override.is_some() {
        (None, None)
    } else {
        parse_pre_tool_use_output(&serde_json::from_str(&text).unwrap_or(Value::Null))
    };
    let output = truncate(&text, context_limit);
    // Bypass Runtime::emit to avoid lifecycle hooks recursively observing their own diagnostics.
    runtime
        .bus
        .emit(RoderEvent::HookRunRecorded(HookRunRecorded {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            tool_id: call.id.clone(),
            tool_name: call.name.clone(),
            hook_event_name: event.to_string(),
            handler_type: handler_type.to_string(),
            status: if denial.is_some() {
                "blocked".to_string()
            } else {
                status.to_string()
            },
            detail,
            output: Some(output),
            timestamp: OffsetDateTime::now_utc(),
        }));
    HookOutcome {
        denial,
        updated_input,
    }
}

async fn run_command_handler(
    command: &str,
    timeout_seconds: Option<u64>,
    asynchronous: bool,
    payload: &Value,
) -> Result<String, String> {
    let mut process = Command::new("sh");
    process.arg("-lc").arg(command);
    if let Some(cwd) = payload.get("cwd").and_then(Value::as_str)
        && !cwd.is_empty()
    {
        process.current_dir(cwd);
    }
    if asynchronous {
        process
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        return process
            .spawn()
            .map(|_| "async hook started".to_string())
            .map_err(|error| error.to_string());
    }
    process
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let result = async {
        let mut child = process.spawn().map_err(|error| error.to_string())?;
        use tokio::io::AsyncWriteExt;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.to_string().as_bytes())
                .await
                .map_err(|error| error.to_string())?;
        }
        let output = child
            .wait_with_output()
            .await
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).to_string())
        }
    };
    match tokio::time::timeout(
        Duration::from_secs(timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS)),
        result,
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err("hook timed out".to_string()),
    }
}

/// Parses the Codex `PreToolUse` output contract.
pub(super) fn parse_pre_tool_use_output(parsed: &Value) -> (Option<String>, Option<Value>) {
    if let Some(output) = parsed.get("hookSpecificOutput") {
        let decision = output.get("permissionDecision").and_then(Value::as_str);
        let reason = output
            .get("permissionDecisionReason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_string);
        let updated = output.get("updatedInput").cloned();
        return match decision {
            Some("deny") => (
                Some(reason.unwrap_or_else(|| DEFAULT_DENIAL_REASON.to_string())),
                None,
            ),
            Some("allow") => (None, updated),
            _ => (None, None),
        };
    }
    let denial = parsed
        .get("decision")
        .and_then(Value::as_str)
        .filter(|decision| *decision == "deny" || *decision == "block")
        .map(|_| {
            parsed
                .get("reason")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| DEFAULT_DENIAL_REASON.to_string())
        });
    (denial, parsed.get("updatedInput").cloned())
}
