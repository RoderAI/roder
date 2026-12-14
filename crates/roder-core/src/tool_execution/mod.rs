mod events;
mod execute;
mod external;

use std::sync::Arc;

use roder_api::ToolSchemaPolicy;
use roder_api::events::*;
use roder_api::policy_mode::{PolicyDecision, PolicyMode};
use roder_api::tools::{ToolCall, ToolResult};
use roder_api::transcript::{ToolResultRecord, tool_display_payload};
use serde_json::Value;
use time::OffsetDateTime;

use crate::policy_gate::DefaultPolicyGate;
use crate::runtime::Runtime;
use crate::tool_preview::file_change_preview;
use crate::tool_validation::{
    emit_tool_validation_recorded, validate_tool_call_arguments, validation_error_tool_result,
};
use crate::workspace_tools::native_tool_uses_remote_workspace;

impl Runtime {
    pub(crate) async fn route_tool_call(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        mut call: roder_api::inference::ToolCallCompleted,
        workspace: Option<&str>,
        deadline: Option<OffsetDateTime>,
        provider_output: Option<&mut Option<ToolResult>>,
    ) -> anyhow::Result<ToolResultRecord> {
        let _execution_permit = self
            .execution_lease
            .as_ref()
            .map(|lease| lease.enter())
            .transpose()?;
        let mut parsed_args: Value = serde_json::from_str(&call.arguments)
            .unwrap_or_else(|_| serde_json::json!({ "raw": call.arguments }));
        if is_subagent_task_tool(&call.name)
            && let Some(deadline) = deadline
        {
            let remaining =
                crate::runtime::deadline_remaining_seconds(Some(deadline)).unwrap_or_default();
            if remaining <= crate::runtime::MIN_CHILD_DEADLINE_SECONDS {
                return self
                    .finish_tool_error(
                        thread_id,
                        turn_id,
                        call.id,
                        Some(call.name),
                        format!("deadline policy skipped subagent work: {remaining}s remaining"),
                        &parsed_args,
                        true,
                    )
                    .await;
            }
            if let Some(object) = parsed_args.as_object_mut() {
                object
                    .entry("parent_deadline_seconds".to_string())
                    .or_insert_with(|| serde_json::json!(remaining));
                call.arguments = serde_json::to_string(&parsed_args)?;
            }
        }
        self.emit(RoderEvent::ToolCallRequested(ToolCallRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            tool_id: call.id.clone(),
            tool_name: call.name.clone(),
            display_payload: tool_display_payload(Some(&call.name), Some(&parsed_args), None),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.emit(crate::retrieval_metrics::route_choice_event(
            thread_id,
            turn_id,
            &call.name,
            &parsed_args,
        ))
        .await;
        /*
         * External tools are checked before the registry so a host-declared tool shadows a
         * built-in of the same name, matching the advertised toolset (`filtered_tool_specs`).
         * They skip schema validation and the policy gate: the host supplied the schema and
         * executes the call itself.
         */
        let overrides = self.thread_turn_overrides(thread_id).await?;
        if overrides
            .external_tools
            .iter()
            .any(|spec| spec.name == call.name)
        {
            return self
                .execute_external_tool_call(thread_id, turn_id, &call, parsed_args)
                .await;
        }
        /*
         * Allowlists gate dispatch, not just advertisement: models call unadvertised
         * tools by name from training priors, and in bypass/auto-approve configs the
         * policy gate would otherwise execute them. The task ledger tool is exempt
         * because eval turns advertise it outside `filtered_tool_specs`.
         */
        if call.name != crate::runtime::TASK_LEDGER_TOOL_NAME {
            let runtime_allowlist = self.status().await.tool_allowlist;
            if !crate::runtime::allowlist_permits(&runtime_allowlist, &call.name)
                || !crate::runtime::allowlist_permits(&overrides.tool_allowlist, &call.name)
            {
                let message = format!("tool {} is not permitted by the tool allowlist", call.name);
                return self
                    .finish_tool_error(
                        thread_id,
                        turn_id,
                        call.id,
                        Some(call.name),
                        message,
                        &parsed_args,
                        true,
                    )
                    .await;
            }
        }
        let Some(executor) = self.tool_registry.get(&call.name) else {
            emit_tool_validation_recorded(
                self,
                thread_id,
                turn_id,
                &call.id,
                &call.name,
                ToolCallValidationFailureClass::UnknownTool,
                ToolCallValidationRepairStatus::NotNeeded,
                "tool is not registered".to_string(),
            )
            .await;
            let item = self
                .finish_tool_error(
                    thread_id,
                    turn_id,
                    call.id,
                    Some(call.name),
                    "tool not found".to_string(),
                    &parsed_args,
                    false,
                )
                .await?;
            let tool_name = item.name.as_deref().unwrap_or("unknown");
            self.emit(crate::retrieval_metrics::route_failed_event(
                thread_id,
                turn_id,
                tool_name,
                "tool is not registered",
            ))
            .await;
            self.emit(crate::retrieval_metrics::unknown_tool_result_event(
                thread_id, turn_id, tool_name,
            ))
            .await;
            return Ok(item);
        };
        let spec = executor
            .spec()
            .normalized_for_model(ToolSchemaPolicy::strict());
        let arguments = match validate_tool_call_arguments(
            &call.arguments,
            &spec,
            thread_id,
            turn_id,
            &call.id,
            self,
        )
        .await
        {
            Ok(arguments) => arguments,
            Err(error) => {
                let item = validation_error_tool_result(&call.id, &call.name, &parsed_args, error);
                self.persist_and_emit_tool_result(thread_id, turn_id, &item, None)
                    .await?;
                self.emit(crate::retrieval_metrics::route_failed_event(
                    thread_id,
                    turn_id,
                    &call.name,
                    "tool argument validation failed",
                ))
                .await;
                return Ok(item);
            }
        };
        let mut runtime_config = self.status().await;
        let mode = self.effective_policy_mode_for_thread(thread_id).await;
        runtime_config.policy_mode = mode;
        let tool_call = ToolCall {
            id: call.id.clone(),
            name: call.name.clone(),
            arguments,
            raw_arguments: call.arguments.clone(),
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
        };
        let workspace_root = workspace.or(runtime_config.workspace.as_deref());
        let tool_call = match crate::hooks::run_pre_tool_use(
            self,
            thread_id,
            turn_id,
            workspace_root,
            &tool_call,
        )
        .await
        {
            crate::hooks::PreToolUseResult::Continue(None) => tool_call,
            crate::hooks::PreToolUseResult::Continue(Some(arguments)) => ToolCall {
                raw_arguments: serde_json::to_string(&arguments)?,
                arguments,
                ..tool_call
            },
            crate::hooks::PreToolUseResult::Denied(reason) => {
                let tool_args = tool_call.arguments;
                return self
                    .finish_tool_error(
                        thread_id,
                        turn_id,
                        tool_call.id,
                        Some(tool_call.name),
                        format!("hook denied tool call: {reason}"),
                        &tool_args,
                        true,
                    )
                    .await;
            }
        };
        let mut ctx = self.tool_execution_context(
            thread_id.clone(),
            turn_id.clone(),
            mode,
            workspace_root,
            Some(&runtime_config.command_shell),
        );
        if let Some(remaining) = crate::runtime::deadline_remaining_seconds(deadline) {
            ctx = ctx.with_deadline_remaining_seconds(remaining);
        }
        if let Some(selection) = self
            .parent_model_selection_for_subagents(thread_id, turn_id)
            .await
        {
            ctx = ctx.with_parent_model_selection(selection);
        }
        let native_workspace_tool = native_tool_uses_remote_workspace(&tool_call.name);
        let runner_binding = if native_workspace_tool {
            Some(
                self.runner_binding_for_thread(thread_id)
                    .await
                    .map_err(|err| format!("remote runner workspace is unavailable: {err}")),
            )
        } else {
            None
        };
        let decision = DefaultPolicyGate::new()
            .decide_with_contributors(&tool_call, mode, &ctx, &self.registry.policy_contributors)
            .await?;
        self.emit_policy_decision(thread_id, turn_id, &tool_call, mode, decision.clone())
            .await;
        if matches!(decision, PolicyDecision::AutoApproved { .. }) && mode == PolicyMode::Bypass {
            self.emit(RoderEvent::PolicyBypassActive(PolicyBypassActive {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                tool_id: tool_call.id.clone(),
                tool_name: tool_call.name.clone(),
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;
        }
        if let PolicyDecision::Denied { reason } = decision {
            if let Some(event) = crate::plan_review::plan_review_for_blocked_tool(
                thread_id, turn_id, &tool_call, mode,
            ) {
                self.emit(event).await;
            }
            let tool_name = tool_call.name.clone();
            let item = self
                .finish_tool_error(
                    thread_id,
                    turn_id,
                    tool_call.id,
                    Some(tool_call.name),
                    format!("policy denied tool call: {reason}"),
                    &parsed_args,
                    true,
                )
                .await?;
            self.emit(crate::retrieval_metrics::route_failed_event(
                thread_id,
                turn_id,
                &tool_name,
                "policy denied tool call",
            ))
            .await;
            return Ok(item);
        }

        let local_preview_allowed = match &runner_binding {
            None => true,
            Some(Ok(None)) => self.allows_local_workspaces(),
            Some(Ok(Some(_))) | Some(Err(_)) => false,
        };
        if local_preview_allowed
            && let Some(preview) = file_change_preview(&tool_call, workspace_root)
        {
            self.emit(RoderEvent::FileChangePreviewReady(preview)).await;
        }

        if let PolicyDecision::RequiresApproval { reason } = &decision
            && !self
                .request_tool_approval(thread_id, turn_id, &tool_call, reason.clone(), &ctx)
                .await?
        {
            let tool_name = tool_call.name.clone();
            let item = self
                .finish_tool_error(
                    thread_id,
                    turn_id,
                    tool_call.id,
                    Some(tool_call.name),
                    "policy rejected tool call: approval denied".to_string(),
                    &parsed_args,
                    true,
                )
                .await?;
            self.emit(crate::retrieval_metrics::route_failed_event(
                thread_id,
                turn_id,
                &tool_name,
                "approval denied",
            ))
            .await;
            return Ok(item);
        }
        ctx.effective_mode = self.effective_policy_mode_for_thread(thread_id).await;

        self.execute_authorized_tool(
            thread_id,
            turn_id,
            call,
            tool_call,
            parsed_args,
            executor,
            ctx,
            runner_binding,
            workspace_root,
            runtime_config.file_backed_dynamic_context,
            deadline,
            provider_output,
        )
        .await
    }

    pub(super) async fn persist_and_emit_tool_result(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item: &ToolResultRecord,
        preview: Option<serde_json::Value>,
    ) -> anyhow::Result<()> {
        self.persist_turn_item(
            thread_id,
            turn_id,
            &roder_api::transcript::TranscriptItem::ToolResult(item.clone()),
        )
        .await?;
        let mut display_payload = item.display_payload.clone();
        if let Some(preview) = preview {
            display_payload.get_or_insert_with(|| serde_json::json!({}))["chromePreview"] = preview;
        }
        self.emit(RoderEvent::ToolCallCompleted(ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            tool_id: item.id.clone(),
            tool_name: item.name.clone(),
            display_payload,
            is_error: item.is_error,
            output: Some(item.result.clone()),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)] // reason: compact helper eliminating six duplicated error-return blocks
    pub(super) async fn finish_tool_error(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        tool_id: String,
        tool_name: Option<String>,
        result: String,
        args_for_display: &Value,
        include_name_in_display: bool,
    ) -> anyhow::Result<ToolResultRecord> {
        let display_payload = tool_display_payload(
            include_name_in_display
                .then_some(tool_name.as_deref())
                .flatten(),
            Some(args_for_display),
            None,
        );
        let item = ToolResultRecord {
            id: tool_id,
            name: tool_name,
            result,
            display_payload,
            is_error: true,
        };
        self.persist_and_emit_tool_result(thread_id, turn_id, &item, None)
            .await?;
        Ok(item)
    }
}

fn is_subagent_task_tool(name: &str) -> bool {
    name == "task" || (name.starts_with("task_") && !name.contains('.'))
}

/// Adapter exposing [`Runtime::route_tool_call`] as a [`TurnToolExecutor`] so a
/// provider that drives its own in-stream agent loop can execute read/write/shell
/// tool calls through Roder's registry and policy mid-stream.
pub(crate) struct RuntimeTurnToolExecutor {
    pub(crate) runtime: Arc<Runtime>,
    pub(crate) thread_id: ThreadId,
    pub(crate) turn_id: TurnId,
    pub(crate) workspace: Option<String>,
    pub(crate) deadline: Option<OffsetDateTime>,
}

#[async_trait::async_trait]
impl roder_api::inference::TurnToolExecutor for RuntimeTurnToolExecutor {
    async fn execute(
        &self,
        call: roder_api::inference::ToolCallCompleted,
    ) -> anyhow::Result<roder_api::inference::TurnToolOutcome> {
        let tool_item = roder_api::transcript::TranscriptItem::ToolCall(
            roder_api::transcript::ToolCallRecord {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            },
        );
        self.runtime
            .persist_turn_item(&self.thread_id, &self.turn_id, &tool_item)
            .await?;

        let mut provider_output = None;
        let record = self
            .runtime
            .route_tool_call(
                &self.thread_id,
                &self.turn_id,
                call,
                self.workspace.as_deref(),
                self.deadline,
                Some(&mut provider_output),
            )
            .await?;
        Ok(match provider_output {
            Some(output) => roder_api::inference::TurnToolOutcome {
                result: output.text,
                data: output.data,
                is_error: output.is_error,
            },
            None => roder_api::inference::TurnToolOutcome {
                result: record.result,
                data: serde_json::Value::Null,
                is_error: record.is_error,
            },
        })
    }

    fn register_provider_cleanup(
        &self,
        cleanup: std::sync::Arc<dyn roder_api::inference::ProviderTurnCleanup>,
    ) {
        self.runtime
            .register_provider_turn_cleanup(&self.turn_id, cleanup);
    }
}

#[cfg(test)]
mod tests;
