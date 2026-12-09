pub(super) use super::types::TurnState;

use super::reliability_guard::RoundStartAction;
use super::stream_accumulator::{RoundSampleOutcome, StreamRoundOutput};
use super::*;

enum NoToolCallsAction {
    ContinueRound,
    FinishTurn,
}

impl Runtime {
    pub(super) async fn run_turn(
        self: &Arc<Self>,
        req: StartTurnRequest,
        turn_id: TurnId,
        initial_mailbox_ack: Option<MailboxDeliveryAck>,
        mut steering: tokio::sync::watch::Receiver<u64>,
        automatic_goal_turn: bool,
    ) -> anyhow::Result<TurnRunOutcome> {
        let mut state = self
            .prepare_turn(req, turn_id, initial_mailbox_ack, automatic_goal_turn)
            .await?;

        for round_index in 0usize.. {
            match self.check_round_start(&mut state, &mut steering).await? {
                RoundStartAction::Proceed => {}
                RoundStartAction::ContinueNextRound => continue,
                RoundStartAction::StopTurn => return Ok(TurnRunOutcome::Stopped),
            }

            let selected = self.route_round_model(&mut state, round_index).await?;
            let parallel_tool_calls =
                parallel_tool_calls_for_model(&state.cfg, &state.provider, &state.model);
            let tool_choice = if selected.tools.is_empty() {
                ToolChoice::None
            } else {
                ToolChoice::Auto
            };
            let has_verification_tool = selected
                .tools
                .iter()
                .any(|tool| tool.name == crate::verification_gate::VERIFICATION_TOOL_NAME);
            self.maybe_append_model_switch_summary(&mut state, &selected.tools)
                .await?;

            if !selected.capabilities_image_input && transcript_has_images(&state.transcript) {
                self.fail_turn_with_error(
                    &state.req.thread_id,
                    &state.turn_id,
                    format!("provider {} does not support image input", state.provider),
                )
                .await?;
                return Ok(TurnRunOutcome::Stopped);
            }

            self.compact_turn_if_needed(&mut state).await?;
            if round_index == 0 {
                self.complete_context_assembly(
                    &state.req,
                    &state.turn_id,
                    &state.transcript,
                    selected.tool_images,
                )
                .await;
            }

            let active_model_ref = ModelRef::roder(&state.provider, &state.model);
            let speed_policy_decision = state.speed_policy.decision(
                state.runtime_profile,
                &active_model_ref,
                &state.cfg.speed_policy,
            );
            let request_reasoning = reasoning_from_decision(
                speed_policy_decision.as_ref(),
                selected.routing_reasoning.unwrap_or_else(|| {
                    reasoning_for_model(&state.cfg, &state.provider, &state.model)
                }),
            );
            self.active_turn_selections.write().await.insert(
                state.turn_id.clone(),
                ModelSelectionMode::manual(
                    state.provider.clone(),
                    state.model.clone(),
                    request_reasoning.level.clone(),
                ),
            );
            if let Some(limit) = state.reliability.record_model_call(
                &state.cfg.reliability,
                state.runtime_profile == RuntimeProfile::Interactive,
            ) {
                self.fail_turn_due_to_reliability_limit(
                    &state.req.thread_id,
                    &state.turn_id,
                    &state.provider,
                    &state.model,
                    limit,
                    &state.transcript,
                )
                .await?;
                return Ok(TurnRunOutcome::Stopped);
            }

            self.emit(RoderEvent::InferenceStarted(InferenceStarted {
                thread_id: state.req.thread_id.clone(),
                turn_id: state.turn_id.clone(),
                engine_id: selected.engine.id(),
                model: ModelSelection::roder(state.provider.clone(), state.model.clone()),
                reasoning: request_reasoning.clone(),
                speed_policy: speed_policy_decision.clone(),
                deadline_remaining_seconds: deadline_remaining_seconds(state.turn_deadline),
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;

            let mut built = self
                .build_round_request(
                    &state,
                    super::instructions::RoundRequestParams {
                        tools: selected.tools,
                        tool_choice,
                        parallel_tool_calls,
                        tool_images: selected.tool_images,
                        capabilities_tool_calls: selected.capabilities_tool_calls,
                        request_reasoning,
                        speed_policy_decision,
                        routing_decision: selected.routing_decision.as_ref(),
                    },
                )
                .await?;
            if !self
                .enforce_custom_chat_budget(&mut state, &mut built.request, selected.tool_images)
                .await?
            {
                return Ok(TurnRunOutcome::Stopped);
            }
            self.store_compaction_template(
                &state.req.thread_id,
                &built.request,
                built.compaction_instructions,
            )
            .await;

            let eager_tools = EagerTools::new(
                self,
                &built.request.tools,
                &state.thread_overrides.external_tools,
                parallel_tool_calls,
            );
            let output = match self
                .sample_inference_round(
                    &mut state,
                    round_index as u32,
                    &selected.engine,
                    built.request,
                    eager_tools,
                    &mut steering,
                )
                .await?
            {
                RoundSampleOutcome::Completed(output) => *output,
                RoundSampleOutcome::RetryRound => continue,
                RoundSampleOutcome::StopTurn => return Ok(TurnRunOutcome::Stopped),
            };

            state.speed_policy.record_model_output(
                !output.assistant_text.is_empty() || !output.phase_messages.is_empty(),
                output.tool_calls.len(),
            );
            if output.tool_calls.is_empty() {
                match self
                    .handle_no_tool_calls(
                        &mut state,
                        round_index as u32,
                        output,
                        &mut steering,
                        has_verification_tool,
                    )
                    .await?
                {
                    NoToolCallsAction::ContinueRound => continue,
                    NoToolCallsAction::FinishTurn => break,
                }
            }
            if !self
                .execute_tool_round(&mut state, output, parallel_tool_calls, round_index)
                .await?
            {
                return Ok(TurnRunOutcome::Stopped);
            }
        }

        self.finish_turn(state).await
    }

    async fn prepare_turn(
        &self,
        req: StartTurnRequest,
        turn_id: TurnId,
        initial_mailbox_ack: Option<MailboxDeliveryAck>,
        automatic_goal_turn: bool,
    ) -> anyhow::Result<TurnState> {
        self.ensure_execution_authority()?;
        self.goals
            .begin_turn(&req.thread_id, &turn_id, automatic_goal_turn)
            .await?;
        crate::hooks::run_lifecycle(
            self,
            &req.thread_id,
            &turn_id,
            Some(&req.workspace),
            "UserPromptSubmit",
            None,
            serde_json::json!({"prompt": req.message}),
        )
        .await;
        if let Some(ack) = initial_mailbox_ack {
            self.teams
                .mark_mailbox_messages_delivered(&ack.team_id, &turn_id, &ack.message_ids)
                .await?;
        }

        let mut cfg = self.config.read().await.clone();
        let runtime_profile = cfg.runtime_profile;
        let turn_deadline = turn_deadline_for_config(&cfg);
        let deadline_finalization_reserve =
            crate::deadline_policy::finalization_reserve_seconds(cfg.turn_deadline_seconds);
        let selection_mode = self.selection_mode_for_thread(&req.thread_id).await?;
        let concrete_selection = selection_mode
            .as_ref()
            .map(ModelSelectionMode::concrete_selection);
        let default_provider = req
            .provider_override
            .clone()
            .or_else(|| {
                concrete_selection
                    .as_ref()
                    .map(|selection| selection.provider.clone())
            })
            .unwrap_or_else(|| cfg.default_provider.clone());
        let default_model = req
            .model_override
            .clone()
            .or_else(|| {
                concrete_selection
                    .as_ref()
                    .map(|selection| selection.model.clone())
            })
            .unwrap_or_else(|| cfg.default_model.clone());
        if let Some(reasoning) = req.reasoning_override.as_deref().or_else(|| {
            selection_mode
                .as_ref()
                .and_then(ModelSelectionMode::reasoning)
        }) {
            validate_reasoning_effort(&default_provider, &default_model, reasoning)?;
            cfg.reasoning = Some(reasoning.to_string());
        }
        let turn_has_concrete_model_override =
            req.provider_override.is_some() || req.model_override.is_some();
        let (turn_inference_router, turn_inference_router_profile) = match &selection_mode {
            Some(ModelSelectionMode::Auto {
                router_id, profile, ..
            }) if !turn_has_concrete_model_override => (
                RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some(router_id.clone()),
                },
                profile.clone(),
            ),
            _ => (RuntimeInferenceRouterConfig::disabled(), None),
        };
        let provider = default_provider.clone();
        let model = default_model.clone();
        let model_profile = model_profile_for_provider_model(&cfg, &provider, &model);
        let compaction_generation_at_start = self.compaction_generation(&req.thread_id);
        let crate::transcript::TurnTranscript {
            items: transcript,
            stable_head_len,
        } = self.transcript_for_turn(&req, &turn_id).await?;
        let stable_head = transcript[..stable_head_len].to_vec();
        let compacted_this_turn =
            self.compaction_generation(&req.thread_id) != compaction_generation_at_start;
        let agent_swarm_mode_active = self
            .effective_agent_swarm_mode_for_thread(&req.thread_id)
            .await;
        let ultra_mode_active = self.effective_ultra_mode_for_thread(&req.thread_id).await;
        let thread_overrides = self.thread_turn_overrides(&req.thread_id).await?;
        let verification_gate = VerificationGateState::new(req.message.clone(), runtime_profile);
        let routing_transcript_start = transcript.len().saturating_sub(1);
        let turn_prompt = transcript.last().cloned();
        let meter = self.begin_turn_meter(&cfg, &req.thread_id).await;

        Ok(TurnState {
            req,
            turn_id,
            cfg,
            runtime_profile,
            turn_deadline,
            deadline_finalization_reserve,
            default_provider,
            default_model,
            turn_inference_router,
            turn_inference_router_profile,
            provider,
            model,
            model_profile,
            transcript,
            turn_prompt,
            stable_head,
            compacted_this_turn,
            agent_swarm_mode_active,
            ultra_mode_active,
            thread_overrides,
            final_assistant_text: String::new(),
            final_provider_metadata: None,
            verification_gate,
            speed_policy: SpeedPolicyState::default(),
            reliability: TurnReliabilityState::default(),
            turn_finish_reason: None,
            deadline_finalization_requested: false,
            deadline_scoreable_completion_requested: false,
            task_ledger_completion_reminders: 0,
            task_ledger_scoreable_checkpoints: 0,
            todo_continuation: Default::default(),
            empty_tool_call_nudges_used: 0,
            provider_stream_retry_attempts: 0,
            context_limit_recovery_attempts: 0,
            routing_candidates: None,
            routing_transcript_start,
            routing_escalations: 0,
            model_switch_summary_selection: None,
            excluded_models: Vec::new(),
            excluded_providers: Vec::new(),
            excluded_provider_families: Vec::new(),
            forced_round_selection: None,
            model_fallback_attempts: 0,
            meter,
        })
    }

    async fn handle_no_tool_calls(
        &self,
        state: &mut TurnState,
        round_index: u32,
        mut output: StreamRoundOutput,
        steering: &mut tokio::sync::watch::Receiver<u64>,
        has_verification_tool: bool,
    ) -> anyhow::Result<NoToolCallsAction> {
        if self
            .try_fallback_after_refusal(
                state,
                &output.reasoning_text,
                &output.assistant_text,
                round_index,
            )
            .await?
        {
            return Ok(NoToolCallsAction::ContinueRound);
        }
        if output.provider_requests_continuation || output.replayed_tool_call {
            if let Some(metadata) = output.provider_metadata {
                let item = TranscriptItem::ProviderMetadata(metadata);
                self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                    .await?;
                state.transcript.push(item);
            }
            return Ok(NoToolCallsAction::ContinueRound);
        }
        let steers = self.drain_turn_steers(&state.turn_id, steering).await;
        if !steers.is_empty() {
            if let Some(metadata) = output.provider_metadata {
                self.persist_provider_metadata_and_trim(state, metadata)
                    .await?;
            }
            self.append_steers(&state.req, &state.turn_id, &mut state.transcript, steers)
                .await?;
            return Ok(NoToolCallsAction::ContinueRound);
        }
        let has_assistant_output =
            !output.assistant_text.trim().is_empty() || !output.phase_messages.is_empty();
        if !state.deadline_finalization_requested
            && state.req.task_ledger_required
            && state.runtime_profile == RuntimeProfile::Eval
            && state.task_ledger_completion_reminders < TASK_LEDGER_COMPLETION_REMINDER_LIMIT
            && has_assistant_output
            && let Some(prompt) = task_ledger_completion_prompt(&state.transcript)
        {
            state.task_ledger_completion_reminders += 1;
            let item = TranscriptItem::UserMessage(UserMessage::text(prompt));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
            return Ok(NoToolCallsAction::ContinueRound);
        }
        if has_verification_tool
            && !state.deadline_finalization_requested
            && let Some(prompt) = state.verification_gate.next_blocking_prompt()
        {
            state.speed_policy.record_verification_required();
            self.emit(RoderEvent::VerificationRequired(VerificationRequired {
                thread_id: state.req.thread_id.clone(),
                turn_id: state.turn_id.clone(),
                reason: state.verification_gate.reason(),
                changed_files: state.verification_gate.changed_files(),
                tool_evidence: state.verification_gate.tool_evidence.clone(),
                tests_run: state.verification_gate.tests_run.clone(),
                open_gaps: state.verification_gate.open_gaps.clone(),
                timestamp: OffsetDateTime::now_utc(),
            }))
            .await;
            let item = TranscriptItem::UserMessage(UserMessage::text(prompt));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
            return Ok(NoToolCallsAction::ContinueRound);
        }
        if !state.deadline_finalization_requested
            && state.runtime_profile != RuntimeProfile::Eval
            && let Some(prompt) = state.todo_continuation.prompt()
            && !self.goals.goal_owns_turn_continuation(&state.turn_id).await
        {
            if let Some(metadata) = output.provider_metadata {
                self.persist_provider_metadata_and_trim(state, metadata)
                    .await?;
            }
            state.todo_continuation.record_reminder();
            let item = TranscriptItem::UserMessage(UserMessage::text(prompt));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
            return Ok(NoToolCallsAction::ContinueRound);
        }
        if !state.deadline_finalization_requested
            && state.runtime_profile != RuntimeProfile::Interactive
            && state.cfg.reliability.empty_tool_call_nudges > 0
            && state.empty_tool_call_nudges_used < state.cfg.reliability.empty_tool_call_nudges
            && has_assistant_output
        {
            state.empty_tool_call_nudges_used += 1;
            let item = TranscriptItem::UserMessage(UserMessage::text(
                RELIABILITY_CONTINUATION_PROMPT.to_string(),
            ));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
            return Ok(NoToolCallsAction::ContinueRound);
        }
        if state.deadline_finalization_requested
            && output.assistant_text.trim().is_empty()
            && output.phase_messages.is_empty()
        {
            output.assistant_text = format!(
                "Deadline finalization completed without model text. {}",
                turn_partial_result(&state.transcript)
            );
        }
        state.final_assistant_text = output.assistant_text;
        state.final_provider_metadata = output.provider_metadata;
        Ok(NoToolCallsAction::FinishTurn)
    }

    async fn finish_turn(&self, state: TurnState) -> anyhow::Result<TurnRunOutcome> {
        if let Some(metadata) = state.final_provider_metadata {
            self.persist_turn_item(
                &state.req.thread_id,
                &state.turn_id,
                &TranscriptItem::ProviderMetadata(metadata),
            )
            .await?;
        }

        let (cleanup, ownership) = self.await_provider_turn_cleanup(&state.turn_id).await;
        self.record_turn_lifecycle_with_ownership(
            state.req.thread_id.clone(),
            state.turn_id.clone(),
            TurnLifecycleState::Completed,
            cleanup,
            None,
            ownership,
        )
        .await;
        self.emit(RoderEvent::TurnCompleted(TurnCompleted {
            thread_id: state.req.thread_id.clone(),
            turn_id: state.turn_id.clone(),
            usage: None,
            finish_reason: state.turn_finish_reason,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.complete_team_member_turn_with_result(
            &state.req.thread_id,
            &state.turn_id,
            TeamMemberStatus::Completed,
            (!state.final_assistant_text.is_empty()).then_some(state.final_assistant_text),
            None,
        )
        .await?;
        Ok(TurnRunOutcome::Completed)
    }
}
