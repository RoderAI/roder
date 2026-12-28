use super::*;

#[cfg(test)]
mod message_boundary_tests;
#[cfg(test)]
mod status_tests;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn drain_server_events(
        &mut self,
        rx: &mut C::EventReceiver,
        clock: &impl TuiClock,
        mut first: Option<
            Result<roder_api::events::EventEnvelope, tokio::sync::broadcast::error::TryRecvError>,
        >,
    ) -> bool {
        let mut needs_redraw = false;
        loop {
            let envelope = match first.take().unwrap_or_else(|| rx.try_recv()) {
                Ok(envelope) => envelope,
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(skipped)) => {
                    // The broadcast ring buffer overflowed and silently
                    // dropped `skipped` events. Keep draining so a later
                    // `TurnCompleted`/`TurnInterrupted` still in the buffer
                    // is processed instead of being lost with the rest.
                    self.push_event(format!("event stream lagged; dropped {skipped} events"));
                    needs_redraw |= self.agent_activity.stream_lagged();
                    if self.active_turn_id.is_some() {
                        self.lagged_during_active_turn = true;
                    }
                    continue;
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Closed) => {
                    needs_redraw |= self.agent_activity.stream_closed();
                    break;
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Empty) => break,
            };
            if self.remote_panel.is_attached() && !self.owns_native_event(&envelope.event) {
                continue;
            }
            let now = clock.now();
            self.last_event_at = now;
            self.observe_prompt_admission(&envelope.event);
            if self.route_background_agent_event(&envelope.event) {
                // Delegated requests share our dialogs, but their terminal
                // events never reach the foreground turn handler.
                match &envelope.event {
                    RoderEvent::TurnCompleted(ev) => self.clear_prompts_for_turn(&ev.turn_id),
                    RoderEvent::TurnInterrupted(ev) => self.clear_prompts_for_turn(&ev.turn_id),
                    RoderEvent::TurnFailed(ev) => self.clear_prompts_for_turn(&ev.turn_id),
                    _ => {}
                }
                needs_redraw = true;
                continue;
            }
            needs_redraw = true;
            self.push_event(format!("{} #{}", envelope.kind, envelope.seq));
            if matches!(
                envelope.event,
                RoderEvent::RemoteClientConnected(_)
                    | RoderEvent::RemoteClientDisconnected(_)
                    | RoderEvent::RemoteServerStarted(_)
                    | RoderEvent::RemoteServerStopped(_)
            ) {
                self.remote_panel.refresh_attached().await;
            }
            self.remote_panel.apply_event(&envelope);
            if let Some(event) = self.workflows.apply_event(&envelope.event) {
                self.push_event(event);
            }
            self.handle_server_event(envelope.event, now).await;
        }
        needs_redraw
    }

    pub(in crate::app) fn reset_active_turn_counters(&mut self) {
        self.current_turn_input_tokens = 0;
        self.current_turn_output_tokens = 0;
        self.current_turn_reasoning_tokens = None;
        self.current_turn_total_tokens = 0;
        if self.compaction_active {
            self.timeline
                .finish_compaction("Context compaction interrupted.".into());
        }
        self.clear_compaction_progress();
        self.working_status = Default::default();
    }

    async fn handle_server_event(&mut self, event: RoderEvent, now: Instant) {
        match event {
            RoderEvent::TurnStarted(ev) => {
                if self.remote_panel.is_attached()
                    && self.active_turn_id.as_deref() != Some(&ev.turn_id)
                    && ev.thread_id == self.thread_id
                {
                    self.show_dispatched_prompt(&ev.thread_id, &ev.turn_id)
                        .await;
                }
                self.active_turn_id = Some(ev.turn_id);
                self.lagged_during_active_turn = false;
                self.start_active_turn_timer(now);
                self.active_turn_timer.server_start = Some(ev.timestamp);
                self.context_breakdown.begin_turn();
                self.reset_active_turn_counters();
            }
            RoderEvent::ContextCompactionStarted(ev) => {
                self.record_local_compaction_started(
                    ev.original_estimated_tokens,
                    Some(ev.original_item_count),
                );
            }
            RoderEvent::ContextCompactionRecorded(ev) => {
                self.record_local_compaction_completed(
                    ev.original_estimated_tokens,
                    ev.compacted_estimated_tokens,
                    ev.duration_ms,
                );
            }
            RoderEvent::ContextCompactionSkipped(ev) if self.compaction_active => {
                self.timeline
                    .finish_compaction(super::compact::skipped(&ev.reason));
                self.clear_compaction_progress();
            }
            RoderEvent::TurnLifecycleUpdated(ev)
                if self.active_turn_id.as_deref() == Some(&ev.turn_id) =>
            {
                self.working_status.lifecycle(&ev);
            }
            RoderEvent::TurnCompleted(ev)
                if self.active_turn_id.as_deref() == Some(&ev.turn_id) =>
            {
                self.clear_prompts_for_turn(&ev.turn_id);
                self.flush_streaming_animation_for_thread(&ev.thread_id);
                let wall_elapsed = self
                    .active_turn_timer
                    .server_start
                    .and_then(|start| Duration::try_from(ev.timestamp - start).ok());
                let elapsed = self.active_turn_timer.finish(now);
                self.last_completed_turn = self.active_turn_id.take();
                self.lagged_during_active_turn = false;
                self.progress.set(TerminalProgress::Done);
                self.timeline.push_turn_completed(TurnCompletedSummary {
                    wall_elapsed,
                    elapsed,
                    input_tokens: self.current_turn_input_tokens,
                    output_tokens: self.current_turn_output_tokens,
                    reasoning_tokens: self.current_turn_reasoning_tokens,
                    thread_tokens: self.thread_tokens,
                });
                self.reset_active_turn_counters();
                self.submit_next_queued_prompt().await;
            }
            RoderEvent::TurnInterrupted(ev)
                if self.active_turn_id.as_deref() == Some(&ev.turn_id) =>
            {
                self.clear_prompts_for_turn(&ev.turn_id);
                self.flush_streaming_animation_for_thread(&ev.thread_id);
                self.timeline.stop_running_mcp_calls();
                self.active_turn_id = None;
                self.lagged_during_active_turn = false;
                self.active_turn_timer.reset();
                self.progress.set(TerminalProgress::Idle);
                self.reset_active_turn_counters();
            }
            RoderEvent::ContextAssemblyStarted(ev) => {
                self.context_breakdown.start_context_turn(ev.turn_id);
            }
            RoderEvent::ContextBlockAdded(ev) => {
                self.context_breakdown.record_context_block(&ev);
            }
            RoderEvent::ContextAssemblyCompleted(ev) => {
                let prompt_tokens = ev.prompt_estimated_tokens.max(ev.estimated_tokens);
                if prompt_tokens > 0 {
                    self.context_window_tokens =
                        self.context_window_tokens.max(u64::from(prompt_tokens));
                }
            }
            RoderEvent::SkillIndexRendered(ev) => {
                self.context_breakdown.record_skill_index(&ev);
            }
            RoderEvent::InferenceEventReceived(ev) => {
                self.team_ui.record_thread_activity(&ev.thread_id);
                if ev.thread_id == self.thread_id
                    && self.active_turn_id.as_ref() == Some(&ev.turn_id)
                {
                    self.working_status.observe(&ev.event, self.agent_backend);
                }
                self.handle_inference_event(&ev.thread_id, ev.event);
            }
            RoderEvent::TurnFailed(ev) => {
                self.clear_prompts_for_turn(&ev.turn_id);
                self.flush_streaming_animation_for_thread(&ev.thread_id);
                let active = self.active_turn_id.as_deref() == Some(&ev.turn_id);
                let recover_auth =
                    active && !self.flash && self.focused_thread_id() == ev.thread_id;
                if active {
                    self.timeline.stop_running_mcp_calls();
                    self.active_turn_id = None;
                    self.active_turn_timer.reset();
                    self.progress.set(TerminalProgress::Error);
                    self.reset_active_turn_counters();
                }
                if recover_auth && Self::provider_auth_failed(ev.error_kind.as_deref(), &ev.error) {
                    self.offer_auth_recovery(ev.thread_id);
                } else {
                    self.timeline.push_error(ev.error);
                }
            }
            RoderEvent::ToolCallRequested(ev) => {
                self.record_tool_requested_with_id(
                    ev.tool_id,
                    tool_entry_from_display_payload(Some(ev.tool_name), ev.display_payload),
                );
            }
            RoderEvent::HookRunRecorded(ev) => {
                let hook_id = format!(
                    "hook:{}:{}:{}",
                    ev.tool_id,
                    ev.hook_event_name,
                    ev.timestamp.unix_timestamp_nanos()
                );
                self.record_tool_requested_with_id(
                    hook_id.clone(),
                    fallback_entry(format!(
                        "hook {} [{}] {} on {}",
                        ev.hook_event_name, ev.status, ev.handler_type, ev.tool_name
                    )),
                );
                self.record_tool_completed(
                    &hook_id,
                    ev.status != "success",
                    ev.output.or(Some(ev.detail)),
                );
            }
            RoderEvent::PolicyDecisionRecorded(ev) => match ev.decision {
                PolicyDecision::Denied { reason } => {
                    self.record_tool_completed(&ev.tool_id, true, None);
                    self.record_error(format!("tool {} denied: {reason}", ev.tool_name));
                }
                PolicyDecision::RequiresApproval { .. } => {
                    self.record_tool_requested_with_id(
                        ev.tool_id,
                        fallback_entry(format!("{} awaiting approval", ev.tool_name)),
                    );
                }
                PolicyDecision::Allowed | PolicyDecision::AutoApproved { .. } => {}
            },
            RoderEvent::ApprovalRequested(ev) => {
                if ev.thread_id == self.thread_id {
                    self.record_tool_requested_with_id(
                        ev.tool_id,
                        fallback_entry(format!("{} needs approval", ev.tool_name)),
                    );
                }
                self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
                    turn_id: ev.turn_id,
                    approval_id: ev.approval_id,
                    tool_name: ev.tool_name,
                    reason: ev.reason,
                }));
                self.sync_active_turn_wait(now);
            }
            RoderEvent::ApprovalResolved(ev) => {
                self.clear_tool_approval_dialog(&ev.approval_id);
                self.sync_active_turn_wait(now);
                if ev.thread_id == self.thread_id
                    && (!ev.approved || self.agent_backend == AgentBackendChoice::ClaudeCode)
                {
                    self.record_tool_completed(&ev.tool_id, !ev.approved, None);
                }
                if ev.thread_id == self.thread_id && self.remote_panel.is_attached() {
                    self.refresh_thread_state().await;
                }
            }
            RoderEvent::BackendUiUpdated(update) => self.apply_backend_ui(update),
            RoderEvent::BackendQueueUpdated(update) => self.apply_backend_queue(update),
            RoderEvent::BackendModelUpdated(update) => self.apply_backend_model(update),
            RoderEvent::UserInputRequested(ev) => {
                let question = ev
                    .questions
                    .get(0)
                    .and_then(|question| question.get("question"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("user input requested");
                if ev.thread_id == self.thread_id {
                    self.timeline
                        .push_system(format!("user input requested: {question}"));
                }
                match UserInputDialogState::from_event(
                    ev.request_id.clone(),
                    ev.turn_id.clone(),
                    &ev.questions,
                ) {
                    Some(dialog) => {
                        self.user_input_dialog = Some(dialog);
                        self.sync_active_turn_wait(now);
                    }
                    None => {
                        // No answerable questions: resolve immediately with
                        // an empty object so the blocked tool call does
                        // not hang the turn.
                        self.resolve_user_input(ev.request_id.clone(), serde_json::json!({}))
                            .await;
                    }
                }
            }
            RoderEvent::UserInputResolved(ev) => {
                if ev.thread_id == self.thread_id {
                    self.timeline
                        .push_system(format!("user input resolved: {}", short_id(&ev.request_id)));
                }
                // Clear the dialog if it is still open (e.g. resolved by
                // another client) and resume the paused turn.
                if self
                    .user_input_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.request_id == ev.request_id)
                {
                    self.user_input_dialog = None;
                }
                self.sync_active_turn_wait(now);
                if ev.thread_id == self.thread_id && self.remote_panel.is_attached() {
                    self.refresh_thread_state().await;
                }
            }
            RoderEvent::ToolCallCompleted(ev) => {
                self.record_tool_completed(&ev.tool_id, ev.is_error, ev.output);
                if !ev.is_error && ev.thread_id == self.thread_id {
                    self.timeline
                        .attach_chrome_preview(&ev.tool_id, ev.display_payload.as_ref());
                }
            }
            RoderEvent::ToolOutputDelta(ev) => {
                if let Some(timeline) = self.team_timeline_for_thread_mut(&ev.thread_id) {
                    timeline.record_tool_output_delta(&ev.tool_id, &ev.delta);
                } else {
                    self.timeline
                        .record_tool_output_delta(&ev.tool_id, &ev.delta);
                }
            }
            RoderEvent::ThreadGoalUpdated(ev) if ev.thread_id == self.thread_id => {
                self.current_goal = Some(ev.goal);
            }
            RoderEvent::ThreadGoalCleared(ev) if ev.thread_id == self.thread_id => {
                self.current_goal = None;
            }
            RoderEvent::ThreadGoalUpdated(_) | RoderEvent::ThreadGoalCleared(_) => {}
            RoderEvent::AgentSwarmProgress(ev) if ev.thread_id == self.thread_id => {
                self.timeline
                    .record_agent_swarm_progress(&ev.tool_id, ev.snapshot);
            }
            RoderEvent::AgentSwarmProgress(_) => {}
            RoderEvent::SubagentTraceCreated(ev) => {
                self.timeline.record_subagent_trace_created(ev.summary);
            }
            RoderEvent::SubagentTraceDelta(ev) => {
                self.timeline.record_subagent_trace_delta(ev.delta);
            }
            RoderEvent::SubagentTraceStatusChanged(ev) => {
                self.timeline
                    .record_subagent_trace_status(&ev.trace_id, ev.status, ev.detail);
            }
            RoderEvent::SubagentTraceCompleted(ev) => {
                self.timeline.record_subagent_trace_completed(ev.summary);
            }
            RoderEvent::SubagentTraceFailed(ev) => {
                self.timeline.record_subagent_trace_failed(ev.summary);
            }
            RoderEvent::ReviewStarted(ev) if ev.thread_id == self.thread_id => {
                self.review_label = Some(ev.label);
            }
            RoderEvent::ReviewCompleted(ev) if ev.thread_id == self.thread_id => {
                // Render into the timeline as well as the panel: the
                // panel is dismissable, the transcript is not.
                let label = self
                    .review_label
                    .take()
                    .unwrap_or_else(|| ev.review_id.clone());
                self.timeline
                    .push_system(findings_transcript(&label, &ev.output));
                self.review_panel = Some(ReviewPanelState::new(ev.review_id, ev.output));
            }
            RoderEvent::ReviewFailed(ev) if ev.thread_id == self.thread_id => {
                self.record_error(format!("review failed: {}", ev.error));
            }
            RoderEvent::ReviewStarted(_)
            | RoderEvent::ReviewCompleted(_)
            | RoderEvent::ReviewFailed(_) => {}
            RoderEvent::PlanReviewCreated(ev) => {
                self.timeline.record_plan_review_created(ev.review);
            }
            RoderEvent::PlanReviewStatusChanged(ev) => {
                self.timeline
                    .record_plan_review_status(&ev.review_id, ev.status);
            }
            RoderEvent::PlanReviewCommentAdded(ev) => {
                self.timeline.record_plan_review_comment(ev.comment);
            }
            RoderEvent::PlanReviewRewritten(ev) => {
                self.timeline.record_plan_review_rewrite(ev.rewrite);
            }
            RoderEvent::PlanReviewApproved(ev) => {
                self.timeline.record_plan_review_status(
                    &ev.review_id,
                    roder_api::plan_review::PlanReviewStatus::Approved,
                );
            }
            RoderEvent::PlanReviewRejected(ev) => {
                self.timeline.record_plan_review_status(
                    &ev.review_id,
                    roder_api::plan_review::PlanReviewStatus::Rejected,
                );
            }
            RoderEvent::HunkRecorded(ev) => {
                self.timeline.record_hunk(ev.hunk);
            }
            RoderEvent::TeamMemberStatusChanged(ev) => {
                self.team_ui.set_member_status(&ev.member_id, ev.status);
            }
            RoderEvent::TeamMemberCompleted(ev) => {
                self.team_ui.set_member_status(&ev.member_id, ev.status);
            }
            RoderEvent::PolicyModeChanged(ev) if !self.flash => {
                self.policy_mode = ev.new_mode;
                self.push_event(format!(
                    "policy mode changed: {}",
                    policy_mode_label(ev.new_mode)
                ));
            }
            _ => {}
        }
    }

    fn handle_inference_event(
        &mut self,
        thread_id: &str,
        event: roder_api::inference::InferenceEvent,
    ) {
        match event {
            roder_api::inference::InferenceEvent::MessageDelta(delta) => {
                if let Some(timeline) = self.team_timeline_for_thread_mut(thread_id) {
                    timeline.push_assistant_delta_streaming(&delta.text, delta.phase);
                } else {
                    self.timeline
                        .push_assistant_delta_streaming(&delta.text, delta.phase);
                }
            }
            roder_api::inference::InferenceEvent::OutputItemCompleted(item)
                if item["type"] == "message" =>
            {
                if let Some(timeline) = self.team_timeline_for_thread_mut(thread_id) {
                    timeline.end_assistant_message();
                } else {
                    self.timeline.end_assistant_message();
                }
            }
            roder_api::inference::InferenceEvent::ReasoningDelta(delta) => {
                if let Some(timeline) = self.team_timeline_for_thread_mut(thread_id) {
                    timeline.push_reasoning_delta_streaming(&delta.text);
                } else {
                    self.timeline.push_reasoning_delta_streaming(&delta.text);
                }
            }
            roder_api::inference::InferenceEvent::Usage(usage) => {
                self.record_usage(usage);
            }
            roder_api::inference::InferenceEvent::ToolCallStarted(call) => {
                self.record_tool_requested_with_id(call.id, fallback_entry(call.name));
            }
            roder_api::inference::InferenceEvent::ToolCallDelta(delta) => {
                self.record_tool_delta(&delta.id, &delta.arguments_delta);
            }
            roder_api::inference::InferenceEvent::ToolCallCompleted(call) => {
                self.record_tool_requested_with_id(
                    call.id,
                    ToolTimelineEntry::new(call.name, call.arguments),
                );
            }
            roder_api::inference::InferenceEvent::HostedToolCallStarted(call) => {
                self.record_tool_requested_with_id(call.id, fallback_entry(call.name));
            }
            roder_api::inference::InferenceEvent::HostedToolCallCompleted(call) => {
                let tool_id = call.id.clone();
                self.record_tool_requested_with_id(
                    tool_id.clone(),
                    ToolTimelineEntry::new(call.name, call.arguments),
                );
                self.record_tool_completed(&tool_id, false, None);
            }
            roder_api::inference::InferenceEvent::HostedToolCallUpdated(call) => {
                self.record_tool_requested_with_id(
                    call.id.clone(),
                    ToolTimelineEntry::new(call.name, call.arguments),
                );
                if let Some(result) = call.result {
                    self.record_tool_completed(&call.id, result.is_error, Some(result.output));
                } else {
                    self.refresh_open_tool_detail(&call.id);
                }
            }
            roder_api::inference::InferenceEvent::Compaction(compaction) => {
                self.record_compaction_progress(&compaction);
            }
            roder_api::inference::InferenceEvent::ProviderMetadata(metadata) => {
                self.record_provider_metadata(&metadata);
            }
            _ => {}
        }
    }
}
