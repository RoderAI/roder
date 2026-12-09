use std::sync::Arc;
use std::time::Duration;

use roder_api::artifacts::{ContextArtifactKind, CreateArtifactRequest, format_artifact_reference};
use roder_api::events::*;
use roder_api::remote_runner::{RunnerWorkspaceExecutionLeaseRequest, ThreadRunnerBinding};
use roder_api::tools::{
    TOOL_RESULT_FULL_TEXT_KEY, ToolCall, ToolExecutionContext, ToolExecutor, ToolResult,
};
use roder_api::transcript::{ToolResultRecord, tool_display_payload};
use serde_json::Value;
use time::OffsetDateTime;

use crate::runtime::Runtime;
use crate::tool_output::{
    artifact_backed_tool_output, cap_tool_output_lines, should_spill_tool_output,
};

const RUNNER_WORKSPACE_LEASE_ACQUIRE_TIMEOUT_MS: u64 = 60_000;
const RUNNER_WORKSPACE_LEASE_CLEANUP_MARGIN_MS: u64 = 60_000;
const RUNNER_WORKSPACE_LEASE_RELEASE_TIMEOUT_MS: u64 = 60_000;

impl Runtime {
    #[allow(clippy::too_many_arguments)] // reason: internal continuation of route_tool_call after policy approval
    pub(super) async fn execute_authorized_tool(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call: roder_api::inference::ToolCallCompleted,
        tool_call: ToolCall,
        parsed_args: Value,
        executor: Arc<dyn ToolExecutor>,
        mut ctx: ToolExecutionContext,
        runner_binding: Option<Result<Option<ThreadRunnerBinding>, String>>,
        workspace_root: Option<&str>,
        file_backed_dynamic_context: bool,
        deadline: Option<OffsetDateTime>,
        provider_output: Option<&mut Option<ToolResult>>,
    ) -> anyhow::Result<ToolResultRecord> {
        /*
         * Provision only when an approved native workspace tool is about to
         * execute. Text-only, external/MCP, and runtime-control turns never
         * touch the runner. A bound workspace tool must never fall back to
         * local execution: resolution failures become error tool results.
         */
        if let Some(runner_binding) = runner_binding {
            let workspace_error = match runner_binding {
                Ok(Some(binding)) => match self
                    .remote_workspace_for_binding(thread_id, binding)
                    .await
                {
                    Ok(remote) => {
                        ctx = ctx.with_remote_workspace(remote);
                        None
                    }
                    Err(err) => Some(format!("remote runner workspace is unavailable: {err}")),
                },
                Ok(None) if self.allows_local_workspaces() => None,
                Ok(None) => Some(
                    "local workspace execution is disabled and the thread has no remote runner binding"
                        .to_string(),
                ),
                Err(error) => Some(error),
            };
            if let Some(error) = workspace_error {
                return self
                    .finish_tool_error(
                        thread_id,
                        turn_id,
                        call.id,
                        Some(call.name),
                        error,
                        &parsed_args,
                        true,
                    )
                    .await;
            }
        }

        let scheduling_guard = if crate::tool_scheduling::is_coordinator(&tool_call.name) {
            None
        } else {
            self.tool_scheduler.acquire(executor.execution_mode()).await
        };
        let runner_tool_execution_lock = match ctx.handles.remote_workspace.as_ref() {
            Some(remote) => Some(
                self.runner_tool_execution_lock(remote.session.as_ref())
                    .await,
            ),
            None => None,
        };
        let runner_tool_execution_guard = match runner_tool_execution_lock {
            Some(lock) => Some(lock.lock_owned().await),
            None => None,
        };

        ctx.deadline_remaining_seconds = crate::runtime::deadline_remaining_seconds(deadline);
        let mut runner_workspace_execution_lease = None;
        let mut runner_workspace_execution_lease_error = None;
        if let Some(remote) = ctx.handles.remote_workspace.as_ref() {
            let request = runner_workspace_execution_lease_request(ctx.deadline_remaining_seconds);
            let acquire_timeout = Duration::from_millis(request.acquire_timeout_ms.max(1));
            match tokio::time::timeout(
                acquire_timeout,
                remote.session.acquire_workspace_execution_lease(request),
            )
            .await
            {
                Ok(Ok(lease)) => runner_workspace_execution_lease = lease,
                Ok(Err(err)) => {
                    runner_workspace_execution_lease_error = Some(format!(
                        "remote workspace execution lease is unavailable: {err}"
                    ));
                }
                Err(_) => {
                    runner_workspace_execution_lease_error = Some(format!(
                        "timed out after {}ms acquiring the remote workspace execution lease",
                        acquire_timeout.as_millis()
                    ));
                }
            }
        }
        ctx.deadline_remaining_seconds = crate::runtime::deadline_remaining_seconds(deadline);

        let workspace_change_baseline =
            crate::workspace_changes::WorkspaceChangeBaseline::capture_for_tool(
                &tool_call,
                workspace_root,
                self.registry.version_control_resolver(),
            )
            .await;

        self.emit(RoderEvent::ToolCallStarted(ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            tool_id: tool_call.id.clone(),
            tool_name: Some(tool_call.name.clone()),
            display_payload: tool_display_payload(
                Some(&tool_call.name),
                Some(&tool_call.arguments),
                None,
            ),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;

        let mut result = if let Err(error) = self.ensure_execution_authority() {
            tool_execution_error(&tool_call, "runtime_ownership_lost", error.to_string())
        } else if let Some(error) = runner_workspace_execution_lease_error {
            tool_execution_error(&tool_call, "workspace_execution_lease_unavailable", error)
        } else if crate::thread_events::is_event_tool(&tool_call.name) {
            self.execute_event_tool(thread_id, &call, tool_call.arguments.clone())
                .await
        } else if crate::agent_control_tools::is_agent_control_tool(&tool_call.name) {
            self.execute_agent_control_tool(thread_id, turn_id, &call, tool_call.arguments.clone())
                .await
        } else {
            let execution = executor.execute(ctx, tool_call.clone());
            tokio::pin!(execution);
            let execution_result = match runner_workspace_execution_lease.as_ref() {
                Some(lease) => {
                    tokio::select! {
                        biased;
                        lease_lost = lease.wait_lost() => {
                            let message = match lease_lost {
                                Ok(()) => "remote workspace execution lease ended unexpectedly".to_string(),
                                Err(err) => format!("remote workspace execution lease was lost: {err}"),
                            };
                            Err(("workspace_execution_lease_lost", message))
                        }
                        result = &mut execution => {
                            result.map_err(|err| (tool_error_kind(&err), err.to_string()))
                        }
                    }
                }
                None => execution
                    .await
                    .map_err(|err| (tool_error_kind(&err), err.to_string())),
            };
            match execution_result {
                Ok(result) => result,
                Err((kind, message)) => tool_execution_error(&tool_call, kind, message),
            }
        };

        if let Some(lease) = runner_workspace_execution_lease {
            let release = tokio::time::timeout(
                Duration::from_millis(RUNNER_WORKSPACE_LEASE_RELEASE_TIMEOUT_MS),
                lease.release(),
            )
            .await;
            let release_error = match release {
                Ok(Ok(())) => None,
                Ok(Err(err)) => Some(err.to_string()),
                Err(_) => Some(format!(
                    "timed out after {RUNNER_WORKSPACE_LEASE_RELEASE_TIMEOUT_MS}ms"
                )),
            };
            if let Some(error) = release_error {
                result = tool_execution_error(
                    &tool_call,
                    "workspace_execution_lease_release_failed",
                    format!(
                        "tool execution returned, but the remote workspace execution lease could not be released: {error}"
                    ),
                );
            }
        }
        drop(runner_tool_execution_guard);
        drop(scheduling_guard);

        let mut result = self
            .resolve_user_input_request(thread_id, turn_id, result)
            .await?;
        // Taken out first so the whole output never rides through events,
        // hooks or the provider copy; only a spilled artifact keeps it.
        let full_text = take_full_text(&mut result.data);
        crate::hooks::run_post_tool_use(
            self,
            thread_id,
            turn_id,
            workspace_root,
            &tool_call,
            &result.text,
        )
        .await;
        if !crate::agent_control_tools::is_agent_control_tool(&tool_call.name) {
            self.emit_subagent_events(thread_id, turn_id, &parsed_args, &result)
                .await;
        }
        self.emit_policy_exit_plan_request(thread_id, turn_id, &result)
            .await;
        self.emit_hunk_records(&result).await;
        self.emit_workspace_change_observed(
            thread_id,
            turn_id,
            &tool_call,
            &result,
            workspace_change_baseline,
        )
        .await;
        self.emit_media_artifacts(thread_id, turn_id, &result).await;
        self.emit_task_ledger_update(thread_id, turn_id, &result)
            .await;
        self.emit_verification_result(thread_id, turn_id, &result)
            .await;
        if let Some(output) = provider_output {
            *output = Some(result.clone());
        }

        let item_result = self
            .format_tool_output_for_transcript(
                thread_id,
                turn_id,
                &result.id,
                &result.name,
                result.text,
                full_text,
                file_backed_dynamic_context,
            )
            .await?;
        let item = ToolResultRecord {
            id: result.id,
            name: Some(result.name.clone()),
            result: item_result,
            display_payload: tool_display_payload(
                Some(&result.name),
                Some(&parsed_args),
                Some(&result.data),
            ),
            is_error: result.is_error,
        };
        self.persist_and_emit_tool_result(thread_id, turn_id, &item)
            .await?;
        if let Some(event) = crate::retrieval_metrics::result_used_event(
            thread_id,
            turn_id,
            &result.name,
            item.display_payload
                .as_ref()
                .unwrap_or(&serde_json::Value::Null),
            &item.result,
            item.is_error,
        ) {
            self.emit(event).await;
        }
        Ok(item)
    }

    /// `full_text` is the whole result when the tool cut `raw_text` down for
    /// the model. The spill decision and the artifact use it, and so does the
    /// inline excerpt unless `raw_text` already fits the excerpt budget;
    /// without a spill the model sees `raw_text`, line-capped.
    #[allow(clippy::too_many_arguments)] // reason: private helper taking the call's ids plus both result texts
    async fn format_tool_output_for_transcript(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        tool_id: &str,
        tool_name: &str,
        raw_text: String,
        full_text: Option<String>,
        file_backed_dynamic_context: bool,
    ) -> anyhow::Result<String> {
        let spill_text = full_text.as_deref().unwrap_or(&raw_text);
        let original_line_count = spill_text.lines().count() as u64;
        let original_char_count = spill_text.chars().count() as u64;
        let artifact_backed = file_backed_dynamic_context && should_spill_tool_output(spill_text);
        let item_result = if artifact_backed {
            let artifact = self.context_artifacts().create(CreateArtifactRequest {
                kind: ContextArtifactKind::ToolOutput,
                thread_id,
                turn_id,
                source_tool_id: Some(tool_id),
                label: Some(tool_name),
                bytes: spill_text.as_bytes(),
            })?;
            let reference = format_artifact_reference(&artifact, tool_name);
            let inline = artifact_backed_tool_output(spill_text, &raw_text, &reference, tool_name);
            self.emit(RoderEvent::ContextArtifactCreated(ContextArtifactCreated {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                artifact: artifact.clone(),
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;
            self.emit(RoderEvent::ContextArtifactCapped(ContextArtifactCapped {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                artifact_id: artifact.id,
                inline_byte_count: inline.len() as u64,
                original_byte_count: spill_text.len() as u64,
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;
            inline
        } else {
            cap_tool_output_lines(raw_text)
        };
        let inline_char_count = item_result.chars().count() as u64;
        if artifact_backed || inline_char_count < original_char_count {
            self.emit(RoderEvent::ToolOutputTruncated(ToolOutputTruncated {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                tool_id: tool_id.to_string(),
                tool_name: Some(tool_name.to_string()),
                original_line_count,
                original_char_count,
                inline_char_count,
                artifact_backed,
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;
        }
        Ok(item_result)
    }
}

/// Removes the tool's untruncated text ([`TOOL_RESULT_FULL_TEXT_KEY`]) from
/// `data`, if it set one.
fn take_full_text(data: &mut Value) -> Option<String> {
    match data.as_object_mut()?.remove(TOOL_RESULT_FULL_TEXT_KEY)? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

fn runner_workspace_execution_lease_request(
    deadline_remaining_seconds: Option<u64>,
) -> RunnerWorkspaceExecutionLeaseRequest {
    let remaining_ms = deadline_remaining_seconds.map(|seconds| seconds.saturating_mul(1_000));
    let acquire_timeout_ms = remaining_ms
        .map(|remaining| remaining.min(RUNNER_WORKSPACE_LEASE_ACQUIRE_TIMEOUT_MS))
        .unwrap_or(RUNNER_WORKSPACE_LEASE_ACQUIRE_TIMEOUT_MS)
        .max(1);
    let lease_timeout_ms = remaining_ms.map(|remaining| {
        remaining
            .saturating_add(RUNNER_WORKSPACE_LEASE_CLEANUP_MARGIN_MS)
            .max(1)
    });
    RunnerWorkspaceExecutionLeaseRequest {
        execution_id: uuid::Uuid::new_v4().to_string(),
        acquire_timeout_ms,
        lease_timeout_ms,
    }
}

fn tool_error_kind(error: &anyhow::Error) -> &'static str {
    match error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind)
    {
        Some(std::io::ErrorKind::NotFound) => "not_found",
        Some(std::io::ErrorKind::PermissionDenied) => "permission_denied",
        _ => "tool_execution_failed",
    }
}

fn tool_execution_error(tool_call: &ToolCall, kind: &str, message: String) -> ToolResult {
    ToolResult {
        id: tool_call.id.clone(),
        name: tool_call.name.clone(),
        text: message.clone(),
        data: serde_json::json!({
            "error": {
                "kind": kind,
                "message": message,
            }
        }),
        is_error: true,
    }
}
