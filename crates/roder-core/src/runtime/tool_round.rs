use super::stream_accumulator::StreamRoundOutput;
use super::turn_driver::TurnState;
use super::*;

impl Runtime {
    /// Executes the tool calls emitted during a sampling round and returns
    /// `Ok(false)` if the turn must stop due to a deadline or reliability limit.
    pub(super) async fn execute_tool_round(
        self: &Arc<Self>,
        state: &mut TurnState,
        mut output: StreamRoundOutput,
        parallel_tool_calls: bool,
        round_index: usize,
    ) -> anyhow::Result<bool> {
        if let Some(metadata) = output.provider_metadata {
            self.persist_provider_metadata_and_trim(state, metadata)
                .await?;
        }
        output.eager_tools.drain().await?;
        for call in &output.tool_calls {
            if output.eager_tools.scheduled(&call.id) {
                continue;
            }
            let tool_item = TranscriptItem::ToolCall(ToolCallRecord {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            });
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &tool_item)
                .await?;
            state.transcript.push(tool_item);
            self.persist_model_profile_segment(
                &state.req.thread_id,
                &state.turn_id,
                state.model_profile.as_ref(),
                &state.provider,
                &state.model,
                "tool_call",
            )
            .await?;
        }
        if let Some(deadline) = state.turn_deadline
            && deadline_expired(deadline)
        {
            self.fail_turn_due_to_deadline(
                &state.req.thread_id,
                &state.turn_id,
                deadline,
                &state.transcript,
            )
            .await?;
            return Ok(false);
        }
        let mut results = output.eager_tools.take_results(&output.tool_calls);
        let remaining_calls: Vec<ToolCallCompleted> = output
            .tool_calls
            .into_iter()
            .filter(|call| !output.eager_tools.scheduled(&call.id))
            .collect();
        results.extend(
            self.route_tool_calls(
                &state.req.thread_id,
                &state.turn_id,
                remaining_calls,
                parallel_tool_calls,
                Some(state.req.workspace.as_str()),
                state.turn_deadline,
            )
            .await?,
        );
        let reliability_limit = state.reliability.record_tool_results(
            &state.cfg.reliability,
            &results,
            state.runtime_profile == RuntimeProfile::Interactive,
        );
        let mut last_result_index = None;
        for result in results {
            state.verification_gate.record_tool_result(&result);
            state.todo_continuation.record_tool_result(&result);
            let item = TranscriptItem::ToolResult(result);
            if !output.stream_compaction_committed || !state.transcript.contains(&item) {
                state.transcript.push(item);
                last_result_index = Some(state.transcript.len() - 1);
            }
            self.persist_model_profile_segment(
                &state.req.thread_id,
                &state.turn_id,
                state.model_profile.as_ref(),
                &state.provider,
                &state.model,
                "tool_result",
            )
            .await?;
        }
        // Results were persisted during execution; the meter only touches the
        // in-memory copy, so reloads never see it.
        if let Some(index) = last_result_index {
            self.stamp_turn_meter(state, round_index, index).await;
        }
        if let Some(limit) = reliability_limit {
            if limit.decision == ReliabilityLimitDecision::RequestContinuation {
                self.record_reliability_limit_continuation(
                    &state.req.thread_id,
                    &state.turn_id,
                    &state.provider,
                    &state.model,
                    limit,
                )
                .await;
                let notice = state
                    .reliability
                    .notify_failure_streak(&state.cfg.reliability);
                let nudge = TranscriptItem::UserMessage(UserMessage::text(notice));
                self.persist_turn_item(&state.req.thread_id, &state.turn_id, &nudge)
                    .await?;
                state.transcript.push(nudge);
            } else {
                self.fail_turn_due_to_reliability_limit(
                    &state.req.thread_id,
                    &state.turn_id,
                    &state.provider,
                    &state.model,
                    limit,
                    &state.transcript,
                )
                .await?;
                return Ok(false);
            }
        }
        self.compact_turn_if_needed(state).await?;
        Ok(true)
    }

    pub(super) async fn route_tool_calls(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        calls: Vec<ToolCallCompleted>,
        parallel: bool,
        workspace: Option<&str>,
        deadline: Option<OffsetDateTime>,
    ) -> anyhow::Result<Vec<ToolResultRecord>> {
        // Enforce the agent_swarm exclusivity rule: `agent_swarm` must be the
        // only tool call in a model response.
        if let Some(violation) = roder_api::subagents::agent_swarm_batch_violation(
            calls.iter().map(|call| call.name.as_str()),
        ) {
            let message = violation.deny_message();
            return Ok(calls
                .into_iter()
                .map(|call| ToolResultRecord {
                    id: call.id,
                    name: Some(call.name),
                    result: message.clone(),
                    display_payload: None,
                    is_error: true,
                })
                .collect());
        }
        let swarm_call = (calls.len() == 1
            && calls[0].name == roder_api::subagents::AGENT_SWARM_TOOL_NAME)
            .then(|| (calls[0].id.clone(), calls[0].arguments.clone()));
        if let Some((tool_id, args)) = &swarm_call {
            self.emit(RoderEvent::AgentSwarmStarted(
                roder_api::subagents::AgentSwarmStarted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_id: tool_id.clone(),
                    child_count: agent_swarm_child_count(args),
                    timestamp: OffsetDateTime::now_utc(),
                },
            ))
            .await;
        }

        let results = self
            .execute_scheduled_tools(thread_id, turn_id, calls, parallel, workspace, deadline)
            .await?;

        if let Some((tool_id, _)) = &swarm_call
            && let Some(result) = results.iter().find(|result| &result.id == tool_id)
            && let Some((completed, failed, aborted)) = parse_swarm_counts(&result.result)
        {
            self.emit(RoderEvent::AgentSwarmCompleted(
                roder_api::subagents::AgentSwarmCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_id: tool_id.clone(),
                    completed,
                    failed,
                    aborted,
                    timestamp: OffsetDateTime::now_utc(),
                },
            ))
            .await;
        }

        Ok(results)
    }
}

/// Count the children an `agent_swarm` call will launch from its arguments
/// (item-based spawns plus resumes). Lenient: returns 0 on malformed input.
pub(super) fn agent_swarm_child_count(arguments: &str) -> usize {
    serde_json::from_str::<roder_api::subagents::AgentSwarmRequest>(arguments)
        .map(|request| request.items.len() + request.resume_agent_ids.len())
        .unwrap_or(0)
}

/// Parse `completed`/`failed`/`aborted` counts from an `<agent_swarm_result>`
/// summary line, e.g. `<summary>completed: 2, failed: 1</summary>`. Omitted
/// buckets default to 0. Returns `None` when the text is not a swarm result.
pub(super) fn parse_swarm_counts(text: &str) -> Option<(usize, usize, usize)> {
    if !text.contains("<agent_swarm_result>") {
        return None;
    }
    let bucket = |label: &str| -> usize {
        let needle = format!("{label}: ");
        text.find(&needle)
            .map(|start| &text[start + needle.len()..])
            .map(|rest| {
                let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                &rest[..digit_len]
            })
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(0)
    };
    Some((bucket("completed"), bucket("failed"), bucket("aborted")))
}
