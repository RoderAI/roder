use super::reliability_guard::TimeoutHandling;
use super::turn_driver::TurnState;
use super::*;

pub(super) struct StreamRoundOutput {
    pub(super) assistant_text: String,
    pub(super) reasoning_text: String,
    pub(super) phase_messages: Vec<AssistantMessage>,
    pub(super) replayed_tool_call: bool,
    pub(super) tool_calls: Vec<ToolCallCompleted>,
    pub(super) provider_metadata: Option<serde_json::Value>,
    pub(super) provider_requests_continuation: bool,
    pub(super) stream_compaction_committed: bool,
    pub(super) eager_tools: EagerTools,
}

pub(super) enum RoundSampleOutcome {
    Completed(Box<StreamRoundOutput>),
    RetryRound,
    StopTurn,
}

impl Runtime {
    pub(super) async fn sample_inference_round(
        self: &Arc<Self>,
        state: &mut TurnState,
        round_index: u32,
        engine: &Arc<dyn InferenceEngine>,
        request: AgentInferenceRequest,
        mut eager_tools: EagerTools,
        steering: &mut tokio::sync::watch::Receiver<u64>,
    ) -> anyhow::Result<RoundSampleOutcome> {
        let ctx = InferenceTurnContext {
            thread_id: &state.req.thread_id,
            turn_id: &state.turn_id,
            tool_executor: Some(Arc::new(crate::tool_execution::RuntimeTurnToolExecutor {
                runtime: Arc::clone(self),
                thread_id: state.req.thread_id.clone(),
                turn_id: state.turn_id.clone(),
                workspace: Some(state.req.workspace.clone()),
                deadline: state.turn_deadline,
            })),
        };

        // The request carries this transcript; the prompt tokens its
        // completed response reports calibrate the compaction estimate.
        let request_estimate = crate::compaction::estimate_prompt_tokens(
            &state.transcript,
            self.tool_images(&state.provider, &state.model),
        );
        let mut request_usage = crate::compaction::RequestUsage::default();

        let stream_future = preemptible(engine.stream_turn(ctx, request), steering);
        let stream_result = if let Some((deadline, timeout_action)) = state.inference_timeout() {
            match tokio::time::timeout_at(deadline_instant(deadline), stream_future).await {
                Ok(result) => result,
                Err(_) => {
                    return match self
                        .handle_inference_timeout(state, deadline, timeout_action)
                        .await?
                    {
                        TimeoutHandling::ContinueRound => Ok(RoundSampleOutcome::RetryRound),
                        TimeoutHandling::StopTurn => Ok(RoundSampleOutcome::StopTurn),
                    };
                }
            }
        } else {
            stream_future.await
        };

        let mut stream = match stream_result {
            Ok(stream) => stream,
            Err(err) => {
                self.finish_sampling_cleanup(&state.turn_id).await?;
                return self
                    .handle_sampling_error(state, round_index, err, steering)
                    .await;
            }
        };

        // Resolve team membership once per round rather than acquiring the
        // teams lock on every streamed message delta.
        let team_member = self
            .teams
            .member_for_thread(&state.req.thread_id)
            .await
            .map(|(team_id, member)| (team_id, member.id));

        let mut sampling_output = SamplingOutput::default();
        let mut assistant_text = String::with_capacity(256);
        let mut phase_messages = Vec::<AssistantMessage>::new();
        let mut reasoning_text = String::with_capacity(256);
        let mut replayed_tool_call = false;
        let mut tool_calls = Vec::with_capacity(4);
        let mut patch_progress = PatchProgressTracker::default();
        let mut provider_metadata = None;
        let mut provider_requests_continuation = false;
        let mut stream_compaction = turn_compaction::TurnCompaction::new(state.transcript.len());
        let stream_compaction_committed;

        loop {
            let next_future = async {
                loop {
                    tokio::select! {
                        biased;
                        _ = wait_for_steer(steering) => break Some(Err(SamplingPreempted.into())),
                        result = eager_tools.poll_result(), if eager_tools.pending() => {
                            if let Err(error) = result { break Some(Err(error)); }
                        }
                        next = stream.next() => break next,
                    }
                }
            };
            let next = if let Some((deadline, timeout_action)) = state.inference_timeout() {
                match tokio::time::timeout_at(deadline_instant(deadline), next_future).await {
                    Ok(next) => next,
                    Err(_) => {
                        return match self
                            .handle_inference_timeout(state, deadline, timeout_action)
                            .await?
                        {
                            TimeoutHandling::ContinueRound => Ok(RoundSampleOutcome::RetryRound),
                            TimeoutHandling::StopTurn => Ok(RoundSampleOutcome::StopTurn),
                        };
                    }
                }
            } else {
                next_future.await
            };
            let res = next.unwrap_or_else(|| {
                Err(roder_api::provider_error::ProviderFailure::new(
                    roder_api::provider_error::ProviderFailureKind::StreamInterrupted,
                    "provider stream ended before terminal completion",
                )
                .into())
            });
            let mut event = match res {
                Ok(event) => event,
                Err(err) => {
                    drop(stream);
                    eager_tools.drain().await?;
                    for result in eager_tools.take_results(&tool_calls) {
                        state.verification_gate.record_tool_result(&result);
                        state.transcript.push(TranscriptItem::ToolResult(result));
                    }
                    self.finish_sampling_cleanup(&state.turn_id).await?;
                    return self
                        .handle_sampling_error(state, round_index, err, steering)
                        .await;
                }
            };

            let compaction_output = stream_compaction.observe(&mut event)?;
            let defer_completion =
                matches!(&event, InferenceEvent::Completed(_)) && stream_compaction.pending();
            if !defer_completion {
                self.emit(RoderEvent::InferenceEventReceived(InferenceEventReceived {
                    thread_id: state.req.thread_id.clone(),
                    turn_id: state.turn_id.clone(),
                    event: event.clone(),
                    timestamp: OffsetDateTime::now_utc(),
                }))
                .await;
            }
            if compaction_output {
                continue;
            }

            let output_context = OutputContext {
                thread_id: &state.req.thread_id,
                turn_id: &state.turn_id,
                profile: state.model_profile.as_ref(),
                provider: &state.provider,
                model: &state.model,
            };

            match event {
                InferenceEvent::MessageDelta(delta) => {
                    if !delta.text.trim().is_empty() {
                        self.goals.record_activity(&state.turn_id).await;
                    }
                    if let Some((team_id, member_id)) = &team_member {
                        self.emit(RoderEvent::TeamMemberMessageDelta(TeamMemberMessageDelta {
                            team_id: team_id.clone(),
                            member_id: member_id.clone(),
                            member_thread_id: state.req.thread_id.clone(),
                            turn_id: state.turn_id.clone(),
                            delta: delta.text.clone(),
                            timestamp: OffsetDateTime::now_utc(),
                        }))
                        .await;
                    }
                    if is_final_answer_phase(delta.phase.as_deref()) {
                        assistant_text.push_str(&delta.text);
                    } else if let Some(last) = phase_messages.last_mut()
                        && last.phase == delta.phase
                    {
                        last.text.push_str(&delta.text);
                    } else {
                        phase_messages.push(AssistantMessage {
                            text: delta.text,
                            phase: delta.phase,
                        });
                    }
                }
                InferenceEvent::ReasoningDelta(delta) => reasoning_text.push_str(&delta.text),
                InferenceEvent::ToolCallCompleted(call) => {
                    self.goals.record_activity(&state.turn_id).await;
                    if completed_call_replayed(&state.transcript, &call)? {
                        replayed_tool_call = true;
                        continue;
                    }
                    if let Some(progress) = patch_progress.complete(
                        &state.req.thread_id,
                        &state.turn_id,
                        &call.id,
                        &call.name,
                        &call.arguments,
                    ) {
                        self.emit(RoderEvent::PatchProgress(progress)).await;
                    }
                    if !tool_calls
                        .iter()
                        .any(|previous: &ToolCallCompleted| previous.id == call.id)
                    {
                        eager_tools
                            .schedule(
                                self,
                                &output_context,
                                &call,
                                state.req.workspace.as_str(),
                                state.turn_deadline,
                                &mut state.transcript,
                            )
                            .await?;
                        tool_calls.push(call);
                    }
                }
                InferenceEvent::OutputItemCompleted(item) => {
                    sampling_output
                        .complete_item(self, &output_context, item, &mut state.transcript)
                        .await?;
                }
                InferenceEvent::Failed(failure) => {
                    state.speed_policy.record_failure();
                    let error = failure.message;
                    if self
                        .try_recover_from_context_limit(state, &error, false)
                        .await?
                    {
                        return Ok(RoundSampleOutcome::RetryRound);
                    }
                    if self
                        .try_fallback_after_error(state, &error, round_index)
                        .await?
                    {
                        return Ok(RoundSampleOutcome::RetryRound);
                    }
                    self.persist_turn_item(
                        &state.req.thread_id,
                        &state.turn_id,
                        &TranscriptItem::Error(ErrorRecord {
                            message: error.clone(),
                        }),
                    )
                    .await?;
                    self.emit(RoderEvent::TurnFailed(TurnFailed {
                        thread_id: state.req.thread_id.clone(),
                        turn_id: state.turn_id.clone(),
                        error: error.clone(),
                        error_kind: None,
                        usage: None,
                        timestamp: OffsetDateTime::now_utc(),
                    }))
                    .await;
                    self.complete_team_member_turn_with_result(
                        &state.req.thread_id,
                        &state.turn_id,
                        TeamMemberStatus::Failed,
                        (!assistant_text.trim().is_empty()).then_some(assistant_text),
                        Some(error),
                    )
                    .await?;
                    return Ok(RoundSampleOutcome::StopTurn);
                }
                InferenceEvent::Usage(usage) => {
                    request_usage.observe(&usage);
                    self.sync_turn_goal_usage(&state.req.thread_id, &state.turn_id)
                        .await?;
                }
                InferenceEvent::Completed(metadata) => {
                    if let Some(usage) = std::mem::take(&mut request_usage).single_request() {
                        self.observe_prompt_usage(
                            &state.req.thread_id,
                            &state.provider,
                            &state.model,
                            request_estimate,
                            &usage,
                        );
                    }
                    sampling_output
                        .finish(
                            self,
                            &output_context,
                            &assistant_text,
                            &phase_messages,
                            &reasoning_text,
                            &mut state.transcript,
                        )
                        .await?;
                    if stream_compaction.pending() {
                        eager_tools.drain().await?;
                    }
                    stream_compaction_committed = stream_compaction
                        .commit(
                            self,
                            &output_context,
                            &mut provider_metadata,
                            &mut state.transcript,
                            eager_tools.results_snapshot(&tool_calls),
                        )
                        .await?;
                    state.compacted_this_turn |= stream_compaction_committed;
                    if stream_compaction_committed {
                        self.emit(RoderEvent::InferenceEventReceived(InferenceEventReceived {
                            thread_id: state.req.thread_id.clone(),
                            turn_id: state.turn_id.clone(),
                            event: InferenceEvent::Completed(metadata.clone()),
                            timestamp: OffsetDateTime::now_utc(),
                        }))
                        .await;
                    }
                    state.provider_stream_retry_attempts = 0;
                    state.turn_finish_reason = metadata
                        .stop_reason
                        .as_deref()
                        .map(finish_reason_from_stop_reason);
                    break;
                }
                InferenceEvent::Compaction(_)
                | InferenceEvent::HostedToolCallStarted(_)
                | InferenceEvent::HostedToolCallCompleted(_) => {}
                InferenceEvent::ToolCallStarted(call) => {
                    patch_progress.start(&call.id, &call.name);
                }
                InferenceEvent::ToolCallDelta(delta) => {
                    if let Some(progress) = patch_progress.delta(
                        &state.req.thread_id,
                        &state.turn_id,
                        &delta.id,
                        &delta.arguments_delta,
                    ) {
                        self.emit(RoderEvent::PatchProgress(progress)).await;
                    }
                }
                InferenceEvent::ProviderMetadata(metadata) => {
                    if metadata.get("kind").and_then(serde_json::Value::as_str)
                        == Some("reliability_retry_attempt")
                    {
                        state.provider_stream_retry_attempts =
                            state.provider_stream_retry_attempts.saturating_add(1);
                    }
                    provider_requests_continuation |= metadata
                        .get("end_turn")
                        .and_then(serde_json::Value::as_bool)
                        == Some(false);
                    if metadata.get("output").is_none() && metadata.get("compacted_input").is_none()
                    {
                        let item = TranscriptItem::ProviderMetadata(metadata);
                        self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                            .await?;
                        state.transcript.push(item);
                    } else {
                        provider_metadata = Some(metadata);
                    }
                }
            }
        }

        Ok(RoundSampleOutcome::Completed(Box::new(StreamRoundOutput {
            assistant_text,
            reasoning_text,
            phase_messages,
            replayed_tool_call,
            tool_calls,
            provider_metadata,
            provider_requests_continuation,
            stream_compaction_committed,
            eager_tools,
        })))
    }

    async fn handle_sampling_error(
        &self,
        state: &mut TurnState,
        round_index: u32,
        err: anyhow::Error,
        steering: &mut tokio::sync::watch::Receiver<u64>,
    ) -> anyhow::Result<RoundSampleOutcome> {
        if err.is::<SamplingPreempted>() {
            state.provider_stream_retry_attempts = 0;
            return Ok(RoundSampleOutcome::RetryRound);
        }
        if !state.deadline_finalization_requested
            && self
                .retry_sampling_failure(
                    SamplingRetry {
                        thread_id: &state.req.thread_id,
                        turn_id: &state.turn_id,
                        provider: &state.provider,
                        model: &state.model,
                        config: &state.cfg.reliability,
                        error: &err,
                    },
                    &mut state.provider_stream_retry_attempts,
                    steering,
                )
                .await
        {
            return Ok(RoundSampleOutcome::RetryRound);
        }
        let error = err.to_string();
        let typed_overflow = crate::compaction::is_context_overflow_failure(&err);
        if self
            .try_recover_from_context_limit(state, &error, typed_overflow)
            .await?
        {
            return Ok(RoundSampleOutcome::RetryRound);
        }
        if self
            .try_fallback_after_error(state, &error, round_index)
            .await?
        {
            return Ok(RoundSampleOutcome::RetryRound);
        }
        Err(err)
    }
}
