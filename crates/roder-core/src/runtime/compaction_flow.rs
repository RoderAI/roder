use super::turn_driver::TurnState;
use super::*;

impl Runtime {
    /// Runs standard pre/post-round local compaction when enabled and records
    /// whether this turn has compacted.
    pub(super) async fn compact_turn_if_needed(&self, state: &mut TurnState) -> anyhow::Result<()> {
        let generation_before = self.compaction_generation(&state.req.thread_id);
        let transcript = std::mem::take(&mut state.transcript);
        state.transcript = self
            .compact_transcript_if_needed(
                &state.req.thread_id,
                &state.turn_id,
                &state.provider,
                &state.model,
                transcript,
                crate::compaction::CompactionOptions {
                    turn_prompt: state.turn_prompt.clone(),
                    stable_head: state.stable_head.clone(),
                    ..self.compaction_options_for_turn(
                        &state.req.thread_id,
                        !state.compacted_this_turn,
                    )
                },
            )
            .await?;
        state.compacted_this_turn |=
            self.compaction_generation(&state.req.thread_id) != generation_before;
        Ok(())
    }

    /// Enforces custom-chat context-window budgets prior to sampling. Returns
    /// `Ok(false)` when the turn has been failed and must stop.
    pub(super) async fn enforce_custom_chat_budget(
        &self,
        state: &mut TurnState,
        request: &mut AgentInferenceRequest,
        tool_images: ToolImages,
    ) -> anyhow::Result<bool> {
        let Some(window) = state
            .cfg
            .custom_chat_providers
            .get(&state.provider)
            .and_then(|custom| custom.context_window)
        else {
            return Ok(true);
        };
        let max_output = request.output.max_tokens.unwrap_or(2_048);
        let prompt_limit = custom_chat_prompt_limit_for_output(window, max_output);
        request.output.max_tokens = Some(max_output);
        let overhead = custom_chat_request_overhead(request);
        let transcript_limit = prompt_limit.saturating_sub(overhead);
        let latest_input = request
            .transcript
            .iter()
            .rfind(|item| matches!(item, TranscriptItem::UserMessage(_)))
            .map(|item| {
                crate::compaction::estimate_prompt_tokens(std::slice::from_ref(item), tool_images)
            })
            .unwrap_or_default();
        if overhead.saturating_add(latest_input) >= prompt_limit {
            self.fail_turn_with_error(
                &state.req.thread_id,
                &state.turn_id,
                format!(
                    "custom Chat model {} context window ({window} tokens) is too small for the current instructions, tools and latest user input; reduce the input or configured tools (no history was dropped)",
                    state.model
                ),
            )
            .await?;
            return Ok(false);
        }
        if crate::compaction::estimate_prompt_tokens(&state.transcript, tool_images)
            > transcript_limit
        {
            let generation_before = self.compaction_generation(&state.req.thread_id);
            let transcript = std::mem::take(&mut state.transcript);
            state.transcript = self
                .compact_transcript_with_threshold(
                    &state.req.thread_id,
                    &state.turn_id,
                    &state.provider,
                    &state.model,
                    transcript,
                    crate::compaction::CompactionOptions {
                        turn_prompt: state.turn_prompt.clone(),
                        stable_head: state.stable_head.clone(),
                        ..self.compaction_options_for_turn(
                            &state.req.thread_id,
                            !state.compacted_this_turn,
                        )
                    },
                    Some(transcript_limit.max(1)),
                )
                .await?;
            state.compacted_this_turn |=
                self.compaction_generation(&state.req.thread_id) != generation_before;
            request.transcript =
                crate::tool_result_images::request_transcript(&state.transcript, tool_images);
        }
        if overhead.saturating_add(crate::compaction::estimate_prompt_tokens(
            &state.transcript,
            tool_images,
        )) > prompt_limit
        {
            self.fail_turn_with_error(
                &state.req.thread_id,
                &state.turn_id,
                format!(
                    "custom Chat model {} context window ({window} tokens) remains too small after local compaction; reduce the input or configured tools",
                    state.model
                ),
            )
            .await?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Persists provider metadata and trims pre-boundary items when server-side
    /// compaction replaced the prior window.
    pub(super) async fn persist_provider_metadata_and_trim(
        &self,
        state: &mut TurnState,
        metadata: serde_json::Value,
    ) -> anyhow::Result<()> {
        let had_provider_compaction =
            crate::compaction::provider_metadata_has_compaction(&metadata);
        let item = TranscriptItem::ProviderMetadata(metadata);
        self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
            .await?;
        state.transcript.push(item);
        if had_provider_compaction {
            let transcript = std::mem::take(&mut state.transcript);
            state.transcript = crate::compaction::trim_to_last_compaction_boundary(transcript);
            state.compacted_this_turn = true;
        }
        Ok(())
    }

    /// On provider context/prompt-length failures, force-compact (and if needed
    /// strip the last bulky item) then retry the current tool round instead of
    /// failing the turn. Bounded so a permanently oversized suffix still stops.
    pub(super) async fn try_recover_from_context_limit(
        &self,
        state: &mut TurnState,
        error: &str,
        typed_overflow: bool,
    ) -> anyhow::Result<bool> {
        const MAX_CONTEXT_LIMIT_RECOVERY_ATTEMPTS: u32 = 2;
        if !typed_overflow && !crate::compaction::is_context_limit_failure_message(error) {
            return Ok(false);
        }
        if state.context_limit_recovery_attempts >= MAX_CONTEXT_LIMIT_RECOVERY_ATTEMPTS {
            return Ok(false);
        }
        state.context_limit_recovery_attempts =
            state.context_limit_recovery_attempts.saturating_add(1);

        let error_item = TranscriptItem::Error(ErrorRecord {
            message: error.to_string(),
        });
        self.persist_turn_item(&state.req.thread_id, &state.turn_id, &error_item)
            .await?;
        state.transcript.push(error_item);

        // After the first failed recovery, shrink older tool outputs so a
        // second compact can succeed when the retained window itself is still
        // oversized (e.g. a huge tool result in the newest round).
        if state.context_limit_recovery_attempts > 1 {
            crate::compaction::shrink_for_context_retry(&mut state.transcript);
        }

        let force_options = crate::compaction::CompactionOptions {
            allow_repeat: true,
            force: true,
            hysteresis_baseline: None,
            calibration: None,
            preserve_hint: Some(
                "Recover from a provider context/prompt-length limit; preserve the active user goal and recent tool outcomes."
                    .to_string(),
            ),
            turn_prompt: state.turn_prompt.clone(),
 stable_head: state.stable_head.clone(),
        };
        let before_len = state.transcript.len();
        let tool_images = self.tool_images(&state.provider, &state.model);
        let before_tokens =
            crate::compaction::estimate_prompt_tokens(&state.transcript, tool_images);
        state.transcript = self
            .compact_transcript_if_needed(
                &state.req.thread_id,
                &state.turn_id,
                &state.provider,
                &state.model,
                std::mem::take(&mut state.transcript),
                force_options,
            )
            .await?;
        let after_tokens =
            crate::compaction::estimate_prompt_tokens(&state.transcript, tool_images);
        state.compacted_this_turn |= state
            .transcript
            .iter()
            .any(crate::compaction::is_compaction_boundary);

        self.emit(RoderEvent::ReliabilityRetryRecorded(
            ReliabilityRetryRecorded {
                context: ReliabilityContext {
                    thread_id: state.req.thread_id.clone(),
                    turn_id: state.turn_id.clone(),
                    provider: Some(state.provider.clone()),
                    model: Some(state.model.clone()),
                    ..ReliabilityContext::default()
                },
                error_class: ReliabilityErrorClass::ProviderError,
                decision: ReliabilityRetryDecision::Retry,
                attempt: state.context_limit_recovery_attempts,
                max_attempts: MAX_CONTEXT_LIMIT_RECOVERY_ATTEMPTS,
                delay_ms: Some(0),
                details: ReliabilityDetails::redacted(format!(
                    "context_limit_recovery: compact {before_tokens}->{after_tokens} tokens (items {before_len}->{}); {error}",
                    state.transcript.len()
                )),
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;

        // If force-compact did not shrink anything and we still have budget,
        // shrink tool outputs so the next request is not identical.
        if after_tokens >= before_tokens
            && state.context_limit_recovery_attempts < MAX_CONTEXT_LIMIT_RECOVERY_ATTEMPTS
        {
            crate::compaction::shrink_for_context_retry(&mut state.transcript);
        }
        Ok(true)
    }
}
