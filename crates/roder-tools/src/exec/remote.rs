use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use roder_api::remote_runner::{RemoteRunnerSession, RunnerCommandRequest};
use roder_api::tools::TOOL_RESULT_FULL_TEXT_KEY;
use serde_json::json;

use crate::command_shell::command_args_for_shell;
use crate::exec_output::{format_exec_output, trim_output_buffer_to_max_bytes, truncate_output};
use crate::remote_cancel::RemoteCancelOnDrop;

use super::session::ExecSnapshot;
use super::{DEFAULT_MAX_OUTPUT_TOKENS, MAX_BUFFER_BYTES, MAX_REMOTE_COMMAND_TIMEOUT_MS};

pub(super) struct RemoteExecOptions {
    pub(super) command_id: String,
    pub(super) command: String,
    pub(super) cwd_path: PathBuf,
    pub(super) cwd: String,
    pub(super) shell: String,
    pub(super) login: bool,
    pub(super) timeout_ms: Option<u64>,
    pub(super) max_output_tokens: Option<usize>,
}

pub(super) async fn run_remote_exec(
    session: Arc<dyn RemoteRunnerSession>,
    options: RemoteExecOptions,
) -> ExecSnapshot {
    let started = Instant::now();
    let mut cancel_on_drop = RemoteCancelOnDrop::new(session.clone(), options.command_id.clone());
    let request = RunnerCommandRequest {
        command_id: options.command_id.clone(),
        program: options.shell.clone(),
        args: command_args_for_shell(&options.shell, &options.command, options.login),
        cwd: Some(options.cwd_path.clone()),
        env: Vec::new(),
        timeout_ms: options.timeout_ms,
    };
    let output = match options.timeout_ms {
        Some(timeout_ms) => {
            match tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                session.run_command(request),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => {
                    return remote_exec_snapshot(
                        options,
                        started,
                        -1,
                        format!("command timed out after {timeout_ms} milliseconds"),
                        true,
                    );
                }
            }
        }
        None => session.run_command(request).await,
    };
    // The provider future completed and therefore owns any cleanup implied by
    // its result, including an execution error. Keep the guard armed only when
    // the future itself is dropped by a timeout or turn interruption.
    cancel_on_drop.disarm();
    match output {
        Ok(output) => remote_exec_snapshot(
            options,
            started,
            output.exit_code.unwrap_or(-1),
            aggregate_remote_output(&output.stdout, &output.stderr),
            false,
        ),
        Err(err) => remote_exec_snapshot(
            options,
            started,
            -1,
            format!("execution error: {err:#}"),
            false,
        ),
    }
}

fn remote_exec_snapshot(
    options: RemoteExecOptions,
    started: Instant,
    exit_code: i32,
    output: String,
    timed_out: bool,
) -> ExecSnapshot {
    let status = if timed_out {
        "timed_out"
    } else if exit_code == 0 {
        "completed"
    } else {
        "failed"
    };
    // Hold the same 1 MiB as a local session's capture buffer; the rest is
    // reported as dropped.
    let mut output = output;
    let mut nothing_read = 0;
    let dropped_bytes =
        trim_output_buffer_to_max_bytes(&mut output, &mut nothing_read, MAX_BUFFER_BYTES);
    let output = truncate_output(
        &output,
        dropped_bytes,
        options.max_output_tokens,
        DEFAULT_MAX_OUTPUT_TOKENS,
    );
    let duration_ms = started.elapsed().as_millis() as u64;
    let format = |output: &str| {
        format_exec_output(
            Some(exit_code),
            status,
            duration_ms,
            None,
            options.timeout_ms,
            output,
        )
    };
    let mut data = json!({
        "command": options.command,
        "cwd": options.cwd,
        "shell": options.shell,
        "session_id": serde_json::Value::Null,
        "aggregated_output": output.visible,
        "exit_code": exit_code,
        "duration_ms": duration_ms,
        "effective_timeout_ms": options.timeout_ms,
        "status": status,
        "timed_out": timed_out,
        "tty": false,
    });
    if let Some(full) = output.full.as_deref() {
        data[TOOL_RESULT_FULL_TEXT_KEY] = json!(format(full));
    }
    ExecSnapshot {
        text: format(&output.visible),
        data,
        is_error: status != "completed",
    }
}

fn aggregate_remote_output(stdout: &str, stderr: &str) -> String {
    let mut output = stdout.to_string();
    if !stderr.is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(stderr);
    }
    let output = output.trim_end();
    if output.is_empty() {
        "(no output)".to_string()
    } else {
        output.to_string()
    }
}

/// Remote commands are one-shot operations rather than interactive sessions.
/// Keep the provider request, local outer timeout, and reported metadata on the
/// same finite bound even when the surrounding agent turn lasts for hours.
pub(super) fn normalized_remote_timeout_ms(timeout_ms: Option<u64>) -> Option<u64> {
    Some(
        timeout_ms
            .unwrap_or(MAX_REMOTE_COMMAND_TIMEOUT_MS)
            .min(MAX_REMOTE_COMMAND_TIMEOUT_MS),
    )
}
