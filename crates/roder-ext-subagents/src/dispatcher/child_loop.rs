use std::sync::Arc;

use anyhow::{Context, bail};
use futures::StreamExt;
use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, HostedWebSearchConfig, InferenceEvent,
    InferenceTurnContext, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig,
    RuntimeHints,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::subagents::{
    SUBAGENT_SUMMARY_CONTRACT, SubagentExitReason, SubagentRequest, SubagentResult,
};
use roder_api::tools::{
    ToolCall, ToolChoice, ToolExecutionContext, ToolExecutionHandles, ToolRegistry,
};
use roder_api::trace::{
    PagedTraceText, SubagentTraceDelta, SubagentTraceItem, SubagentTraceSink, SubagentTraceStatus,
};
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
    tool_display_payload,
};

use super::InProcessDispatcher;
use super::policy::{effective_lane_for_definition, subagent_developer_instructions};
use super::usage::ChildRunContext;
use crate::trace::{
    TRACE_TEXT_MAX_CHARS, TraceSummaryArgs, emit_trace_completed, emit_trace_delta,
    emit_trace_failed, emit_trace_status_changed, trace_summary,
};
use crate::transcript::{BoundedTranscript, truncate_text};

impl InProcessDispatcher {
    pub(super) async fn run_child_loop(
        &self,
        request: SubagentRequest,
        trace_sink: Option<Arc<dyn SubagentTraceSink>>,
        handles: ToolExecutionHandles,
        context: ChildRunContext,
    ) -> anyhow::Result<SubagentResult> {
        let ChildRunContext {
            parent,
            trace_ids,
            started_at,
            usage,
        } = context;
        let parent_thread_id = &parent.thread_id;
        let parent_turn_id = &parent.turn_id;
        let agent_type = request
            .subagent_type
            .clone()
            .unwrap_or_else(|| self.config.default_agent.clone());
        let definition = self
            .definitions
            .get(&agent_type)
            .with_context(|| format!("unknown subagent type {agent_type:?}"))?;
        let tools = self.filtered_tool_registry_for_request(definition, &request)?;
        let lane = effective_lane_for_definition(&request, definition);
        // Prefer explicit request selection, then role definition model, then the
        // dispatcher startup default. Provider follows the same order so a live
        // parent thread on SuperGrok/Grok is not forced onto the process default
        // (often openai/gpt-5.5) when the model omits overrides.
        let model = request
            .model
            .clone()
            .or_else(|| definition.model.clone())
            .unwrap_or_else(|| self.config.default_model.clone());
        let requested_provider = request
            .provider
            .as_deref()
            .or(self.config.default_provider.as_deref());
        let engine = requested_provider
            .and_then(|provider| self.engines.get(provider))
            .or_else(|| self.engines.default_engine())
            .with_context(|| {
                format!("no inference engine registered for subagent {agent_type:?}")
            })?;
        let provider = engine.id();
        if let Some(requested) = requested_provider
            && requested != provider.as_str()
        {
            bail!(
                "subagent provider {requested:?} is not registered; available engine was {provider:?}"
            );
        }
        let thread_id = trace_ids.child_thread_id.clone();
        let turn_id = trace_ids.child_turn_id.clone();
        let trace_model = Some(model.clone());
        emit_trace_status_changed(
            trace_sink.as_deref(),
            trace_ids.trace_id.clone(),
            parent.clone(),
            SubagentTraceStatus::Running,
            Some("running".to_string()),
        )
        .await;
        let max_result_chars = definition
            .max_result_chars
            .unwrap_or(self.config.default_max_result_chars);
        let mut transcript = BoundedTranscript::new(max_result_chars);
        transcript.push_text("user", request.prompt.clone());

        let mut model_transcript = vec![TranscriptItem::UserMessage(UserMessage::text(
            request.prompt.clone(),
        ))];
        let mut final_message = String::new();
        let mut exit_reason = SubagentExitReason::MaxTurns;
        let max_turns = definition
            .max_turns
            .unwrap_or(self.config.default_max_turns);

        for _ in 0..max_turns {
            usage.begin_step();
            let inference_request = AgentInferenceRequest {
                model: ModelSelection::roder(provider.clone(), model.clone()),
                instructions: InstructionBundle {
                    system: definition.system_prompt.clone(),
                    developer: Some(subagent_developer_instructions(lane, &request)),
                    developer_context: None,
                },
                transcript: model_transcript.clone(),
                tools: tools.specs(),
                tool_choice: if tools.is_empty() {
                    ToolChoice::None
                } else {
                    ToolChoice::Auto
                },
                reasoning: ReasoningConfig::default(),
                output: OutputConfig::default(),
                runtime: RuntimeHints {
                    trace_id: Some(format!("{parent_thread_id}:{parent_turn_id}")),
                    prompt_cache_key: Some(thread_id.clone()),
                    auto_compact_token_limit: None,
                    // Give subagents live (codex-native) web browsing so the swarm
                    // can actually research in parallel, not just reason.
                    hosted_web_search: HostedWebSearchConfig::live(),
                    ..RuntimeHints::default()
                },
                metadata: serde_json::json!({
                    "subagent": {
                        "agent_type": agent_type,
                        "lane": lane.as_str(),
                        "summary_contract": SUBAGENT_SUMMARY_CONTRACT,
                        "parent_deadline_seconds": request.parent_deadline_seconds,
                        "parent_thread_id": parent_thread_id,
                        "parent_turn_id": parent_turn_id,
                    }
                }),
            };
            let ctx = InferenceTurnContext {
                thread_id: &thread_id,
                turn_id: &turn_id,
                tool_executor: None,
            };
            let mut stream = engine.stream_turn(ctx, inference_request).await?;
            let mut assistant_text = String::new();
            let mut tool_calls = Vec::new();

            while let Some(event) = stream.next().await.transpose()? {
                match event {
                    InferenceEvent::MessageDelta(delta) => {
                        assistant_text.push_str(&delta.text);
                        emit_trace_delta(
                            trace_sink.as_deref(),
                            SubagentTraceDelta {
                                trace_id: trace_ids.trace_id.clone(),
                                parent: parent.clone(),
                                item: SubagentTraceItem::Message {
                                    role: "assistant".to_string(),
                                    content: PagedTraceText::capped(
                                        delta.text,
                                        TRACE_TEXT_MAX_CHARS,
                                    ),
                                },
                            },
                        )
                        .await;
                    }
                    InferenceEvent::ToolCallCompleted(call) => {
                        transcript.push_tool_call(call.id.clone(), call.name.clone());
                        let input = serde_json::from_str(&call.arguments).unwrap_or_else(
                            |_| serde_json::json!({ "raw": call.arguments.clone() }),
                        );
                        emit_trace_delta(
                            trace_sink.as_deref(),
                            SubagentTraceDelta {
                                trace_id: trace_ids.trace_id.clone(),
                                parent: parent.clone(),
                                item: SubagentTraceItem::ToolCall {
                                    tool_id: call.id.clone(),
                                    tool_name: call.name.clone(),
                                    input,
                                },
                            },
                        )
                        .await;
                        tool_calls.push(call);
                    }
                    InferenceEvent::Usage(next_usage) => usage.observe(next_usage),
                    InferenceEvent::Completed(CompletionMetadata { stop_reason, .. }) => {
                        if stop_reason.as_deref() != Some("tool_calls") && tool_calls.is_empty() {
                            exit_reason = SubagentExitReason::Completed;
                        }
                    }
                    InferenceEvent::Failed(failure) => {
                        bail!("subagent inference failed: {}", failure.message);
                    }
                    InferenceEvent::ReasoningDelta(delta) => {
                        emit_trace_delta(
                            trace_sink.as_deref(),
                            SubagentTraceDelta {
                                trace_id: trace_ids.trace_id.clone(),
                                parent: parent.clone(),
                                item: SubagentTraceItem::Reasoning {
                                    content: PagedTraceText::capped(
                                        delta.text,
                                        TRACE_TEXT_MAX_CHARS,
                                    ),
                                },
                            },
                        )
                        .await;
                    }
                    InferenceEvent::ToolCallStarted(started) => {
                        emit_trace_delta(
                            trace_sink.as_deref(),
                            SubagentTraceDelta {
                                trace_id: trace_ids.trace_id.clone(),
                                parent: parent.clone(),
                                item: SubagentTraceItem::ToolCall {
                                    tool_id: started.id,
                                    tool_name: started.name,
                                    input: serde_json::json!({}),
                                },
                            },
                        )
                        .await;
                    }
                    InferenceEvent::ToolCallDelta(_)
                    | InferenceEvent::HostedToolCallStarted(_)
                    | InferenceEvent::HostedToolCallCompleted(_)
                    | InferenceEvent::HostedToolCallUpdated(_)
                    | InferenceEvent::Compaction(_)
                    | InferenceEvent::ProviderMetadata(_) => {}
                    InferenceEvent::OutputItemCompleted(item) => {
                        model_transcript.push(TranscriptItem::ProviderMetadata(
                            serde_json::json!({"output":[item]}),
                        ));
                    }
                }
            }

            if tool_calls.is_empty() {
                final_message = truncate_text(&assistant_text, max_result_chars);
                transcript.push_text("assistant", final_message.clone());
                if exit_reason != SubagentExitReason::Completed {
                    exit_reason = SubagentExitReason::Completed;
                }
                break;
            }

            if !assistant_text.is_empty() {
                transcript.push_text("assistant", assistant_text.clone());
                model_transcript.push(TranscriptItem::AssistantMessage(AssistantMessage {
                    text: assistant_text,
                    phase: None,
                }));
            }
            for call in tool_calls {
                model_transcript.push(TranscriptItem::ToolCall(ToolCallRecord {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                }));
                let tool_id = call.id.clone();
                let result = execute_tool(&tools, &thread_id, &turn_id, &handles, call).await?;
                transcript.push_text("tool", result.result.clone());
                emit_trace_delta(
                    trace_sink.as_deref(),
                    SubagentTraceDelta {
                        trace_id: trace_ids.trace_id.clone(),
                        parent: parent.clone(),
                        item: SubagentTraceItem::ToolResult {
                            tool_id,
                            is_error: result.is_error,
                            output: PagedTraceText::capped(
                                result.result.clone(),
                                TRACE_TEXT_MAX_CHARS,
                            ),
                        },
                    },
                )
                .await;
                model_transcript.push(TranscriptItem::ToolResult(result));
            }
        }

        if final_message.is_empty() && exit_reason == SubagentExitReason::MaxTurns {
            final_message = "subagent reached max_turns without a final message".to_string();
        }

        let usage = usage.snapshot();
        let final_status = match exit_reason {
            SubagentExitReason::Completed => SubagentTraceStatus::Completed,
            SubagentExitReason::Cancelled => SubagentTraceStatus::Cancelled,
            SubagentExitReason::Failed
            | SubagentExitReason::MaxTurns
            | SubagentExitReason::Timeout => SubagentTraceStatus::Failed,
        };
        let final_summary = trace_summary(TraceSummaryArgs {
            trace_ids: &trace_ids,
            parent: &parent,
            request: &request,
            default_role: &agent_type,
            model: trace_model.clone(),
            status: final_status.clone(),
            started_at,
            usage: usage.clone(),
            latest_activity: Some(match exit_reason {
                SubagentExitReason::Completed => "completed".to_string(),
                SubagentExitReason::MaxTurns => "reached max_turns".to_string(),
                SubagentExitReason::Timeout => "timed out".to_string(),
                SubagentExitReason::Cancelled => "cancelled".to_string(),
                SubagentExitReason::Failed => "failed".to_string(),
            }),
            error_summary: (final_status == SubagentTraceStatus::Failed)
                .then(|| final_message.clone()),
            exit_reason: Some(exit_reason.clone()),
        });
        if final_status == SubagentTraceStatus::Completed {
            emit_trace_completed(trace_sink.as_deref(), final_summary).await;
        } else {
            emit_trace_failed(trace_sink.as_deref(), final_summary, final_message.clone()).await;
        }

        Ok(SubagentResult {
            thread_id,
            turn_id,
            agent_type,
            model: Some(model),
            final_message,
            usage,
            exit_reason: exit_reason.clone(),
            transcript: self
                .config
                .include_child_transcript
                .then(|| transcript.to_json()),
            metadata: serde_json::json!({
                "lane": lane.as_str(),
                "exit_reason": exit_reason,
                "summary_contract": SUBAGENT_SUMMARY_CONTRACT,
            }),
        })
    }
}

/// Build the tool-execution handles a child runs with: it inherits the parent
/// turn's workspace, remote workspace, process runner, and context-artifact
/// access so its file/shell/search tools operate on the same repository, but it
/// does NOT inherit the goal controller or trace sink (the dispatcher emits the
/// child's traces itself, and children must not complete the parent's goal).
fn child_tool_handles(parent: &ToolExecutionHandles) -> ToolExecutionHandles {
    ToolExecutionHandles {
        workspace: parent.workspace.clone(),
        remote_workspace: parent.remote_workspace.clone(),
        process_runner: parent.process_runner.clone(),
        context_artifacts: parent.context_artifacts.clone(),
        subagent_trace_sink: None,
        goal_controller: None,
        // Children do not publish swarm progress (only the lead swarm does).
        swarm_progress_sink: None,
        parent_model_selection: parent.parent_model_selection.clone(),
        execution_barrier: parent.execution_barrier.clone(),
    }
}

pub(super) async fn execute_tool(
    tools: &ToolRegistry,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    handles: &ToolExecutionHandles,
    call: roder_api::inference::ToolCallCompleted,
) -> anyhow::Result<ToolResultRecord> {
    let executor = tools
        .get(&call.name)
        .with_context(|| format!("subagent attempted unavailable tool {:?}", call.name))?;
    let arguments = serde_json::from_str(&call.arguments).with_context(|| {
        format!(
            "subagent tool {:?} emitted invalid JSON arguments",
            call.name
        )
    })?;
    let mut child_ctx =
        ToolExecutionContext::new(thread_id.clone(), turn_id.clone(), PolicyMode::Default);
    child_ctx.handles = child_tool_handles(handles);
    let _scheduling_guard = match handles.execution_barrier.as_ref() {
        Some(barrier) => barrier.acquire(executor.execution_mode()).await,
        None => None,
    };
    let result = executor
        .execute(
            child_ctx,
            ToolCall {
                id: call.id,
                name: call.name,
                raw_arguments: call.arguments,
                arguments,
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
            },
        )
        .await?;
    Ok(ToolResultRecord {
        id: result.id,
        name: Some(result.name),
        result: result.text,
        display_payload: tool_display_payload(None, None, Some(&result.data)),
        is_error: result.is_error,
    })
}

#[cfg(test)]
mod handle_tests {
    use std::sync::Arc;

    use roder_api::tools::{
        LocalProcessRunnerHandle, LocalWorkspaceHandle, ScopedProcessRunner, ScopedWorkspaceHandle,
        ToolExecutionHandles,
    };

    use super::child_tool_handles;

    #[test]
    fn child_inherits_workspace_and_process_but_not_goal_or_trace() {
        let workspace: Arc<dyn ScopedWorkspaceHandle> =
            Arc::new(LocalWorkspaceHandle::new("/tmp/swarm-workspace"));
        let process: Arc<dyn ScopedProcessRunner> = Arc::new(LocalProcessRunnerHandle);
        let parent = ToolExecutionHandles {
            workspace: Some(workspace.clone()),
            process_runner: Some(process.clone()),
            execution_barrier: Some(Arc::new(roder_api::tools::ToolExecutionBarrier::default())),
            ..ToolExecutionHandles::default()
        };

        let child = child_tool_handles(&parent);

        // The child operates on the same workspace/process as the lead turn, so
        // its file/shell tools no longer fail with "workspace handle is not
        // available".
        assert!(
            child.workspace.is_some(),
            "child keeps the workspace handle"
        );
        assert!(Arc::ptr_eq(child.workspace.as_ref().unwrap(), &workspace));
        assert!(child.process_runner.is_some());
        assert!(Arc::ptr_eq(
            child.execution_barrier.as_ref().unwrap(),
            parent.execution_barrier.as_ref().unwrap(),
        ));
        // Children must not carry the parent goal controller or trace sink.
        assert!(child.goal_controller.is_none());
        assert!(child.subagent_trace_sink.is_none());
    }
}
