use roder_api::events::*;
use roder_api::transcript::TranscriptItem;
use time::OffsetDateTime;

use crate::compaction::{
    CompactionOptions, CompactionSkipReason, CompactionSplit, RetentionPolicy,
    build_compaction_record, calibrated_prompt_tokens, compaction_skip_reason, cuts_inside_turn,
    estimate_prompt_tokens, model_entry_for_compaction, prune_avoids_full_compaction,
    prune_tool_outputs_in_transcript, split_transcript_for_summarization, stable_head_len,
    stored_compaction_record,
};
use crate::compaction_summary::CompactionSummaryContext;
use crate::runtime::Runtime;
use crate::tool_result_images::ToolImages;

impl Runtime {
    pub(crate) async fn compact_transcript_if_needed(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        transcript: Vec<TranscriptItem>,
        options: CompactionOptions,
    ) -> anyhow::Result<Vec<TranscriptItem>> {
        self.compact_transcript_with_threshold(
            thread_id, turn_id, provider, model, transcript, options, None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)] // reason: internal turn-orchestration helper threading per-turn state
    pub(crate) async fn compact_transcript_with_threshold(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        transcript: Vec<TranscriptItem>,
        mut options: CompactionOptions,
        threshold_override: Option<u32>,
    ) -> anyhow::Result<Vec<TranscriptItem>> {
        let cfg = self.status().await;
        let engine = self.engine_for(provider)?;
        let requires_native_compaction = engine.requires_native_compaction();
        if requires_native_compaction {
            // Long tool-driven turns can fill the model window more than once.
            // The watermark and hysteresis still prevent repeated compaction
            // of the same window.
            options.allow_repeat = true;
        }
        let images = ToolImages::for_engine(engine.as_ref(), model);
        let mut compaction_model = model_entry_for_compaction(provider, model).cloned();
        let budgets = crate::context_window::model_context_budgets(&cfg, provider, model);
        if let (Some(entry), Some((window, threshold))) = (&mut compaction_model, budgets) {
            entry.context_window = window;
            entry.auto_compact_token_limit = threshold;
        }
        if threshold_override.is_some()
            && let Some(entry) = &mut compaction_model
        {
            // A custom Chat endpoint may share a catalog model ID while having
            // a much smaller context window and no native compaction.
            entry.supports_compaction = false;
        }
        if requires_native_compaction && let Some(entry) = &mut compaction_model {
            // Explicit native compaction must fit within the context window.
            // Trigger at the normal watermark, before a context overflow.
            entry.supports_compaction = false;
        }
        let model_entry = compaction_model.as_ref();
        let threshold = threshold_override
            .or_else(|| budgets.map(|(_, threshold)| threshold))
            .or(cfg.auto_compact_token_limit)
            .map(|threshold| budgets.map_or(threshold, |(window, _)| threshold.min(window)));
        // A threshold override is a budget for the transcript alone, already
        // net of instructions and tools, so it is checked with the plain
        // estimate. Every other threshold is the size of the whole request.
        options.calibration = match threshold_override {
            Some(_) => None,
            None => self.prompt_calibration(thread_id, provider, model),
        };
        let calibration = options.calibration;
        let retention = RetentionPolicy::for_threshold(
            threshold.or_else(|| model_entry.map(|entry| entry.auto_compact_token_limit)),
        )
        .calibrated(calibration)
        .with_turn_prompt(options.turn_prompt.as_ref());
        if !options.allow_repeat
            && !requires_native_compaction
            && cuts_inside_turn(&transcript, retention, images)
        {
            // Older rounds of the active turn are not in any summary yet, so
            // another compaction in this turn shrinks the window.
            options.allow_repeat = true;
        }
        if let Some(reason) =
            compaction_skip_reason(&transcript, model_entry, threshold, &options, images)
        {
            self.emit_compaction_skipped(
                thread_id,
                turn_id,
                reason,
                calibrated_prompt_tokens(&transcript, images, calibration),
                threshold,
                None,
            )
            .await;
            return Ok(transcript);
        }

        let mut working = transcript;
        // Give the native provider the full window on the first attempt.
        let prune_result = if requires_native_compaction {
            crate::compaction::ToolOutputPruneResult {
                items: working.clone(),
                pruned_tool_count: 0,
                tokens_saved: 0,
            }
        } else {
            prune_tool_outputs_in_transcript(&working)
        };
        let pruned_tool_count = prune_result.pruned_tool_count;
        if pruned_tool_count > 0 {
            let tokens_saved = prune_result.tokens_saved;
            working = prune_result.items;
            if !options.force
                && tokens_saved >= crate::compaction::TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS
                && prune_avoids_full_compaction(
                    &crate::compaction::ToolOutputPruneResult {
                        items: working.clone(),
                        pruned_tool_count,
                        tokens_saved,
                    },
                    model_entry,
                    threshold,
                    images,
                    calibration,
                )
            {
                self.emit_compaction_skipped(
                    thread_id,
                    turn_id,
                    CompactionSkipReason::PruneSufficient,
                    calibrated_prompt_tokens(&working, images, calibration),
                    threshold,
                    Some(pruned_tool_count),
                )
                .await;
                return Ok(working);
            }
        }

        if let Some(reason) =
            compaction_skip_reason(&working, model_entry, threshold, &options, images)
        {
            self.emit_compaction_skipped(
                thread_id,
                turn_id,
                reason,
                calibrated_prompt_tokens(&working, images, calibration),
                threshold,
                Some(pruned_tool_count),
            )
            .await;
            return Ok(working);
        }

        if cfg.turn_meter {
            // Turn meters are in-memory only; keep them out of the summary,
            // the history artifact and the retained suffix.
            crate::runtime::strip_turn_meters(&mut working);
        }
        let estimated_tokens = calibrated_prompt_tokens(&working, images, calibration);
        let original_item_count = working.len() as u64;
        let original_estimated_tokens = estimated_tokens;
        let compaction_started_at = std::time::Instant::now();
        self.emit(RoderEvent::ContextCompactionStarted(
            ContextCompactionStarted {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                original_item_count,
                original_estimated_tokens,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;

        match self
            .compact_with_provider(
                thread_id,
                turn_id,
                provider,
                model,
                &working,
                options.preserve_hint.as_deref(),
            )
            .await?
        {
            crate::provider_compaction::NativeCompactionOutcome::Preempted(window) => {
                self.emit_compaction_skipped(
                    thread_id,
                    turn_id,
                    CompactionSkipReason::NewInput,
                    calibrated_prompt_tokens(&window, images, calibration),
                    threshold,
                    None,
                )
                .await;
                return Ok(window);
            }
            crate::provider_compaction::NativeCompactionOutcome::Compacted {
                window: compacted,
                reduced_tool_count,
            } => {
                self.record_compaction_hysteresis(
                    thread_id,
                    estimate_prompt_tokens(&compacted, images),
                );
                self.emit(RoderEvent::ContextCompactionRecorded(
                    ContextCompactionRecorded {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        original_item_count,
                        original_estimated_tokens,
                        compacted_item_count: compacted.len() as u64,
                        compacted_estimated_tokens: calibrated_prompt_tokens(
                            &compacted,
                            images,
                            calibration,
                        ),
                        file_backed: false,
                        strategy: Some("provider_native".into()),
                        pruned_tool_count: Some(pruned_tool_count + reduced_tool_count),
                        duration_ms: u64::try_from(compaction_started_at.elapsed().as_millis())
                            .ok(),
                        timestamp: OffsetDateTime::now_utc(),
                    },
                ))
                .await;
                return Ok(compacted);
            }
            crate::provider_compaction::NativeCompactionOutcome::Unsupported => {}
        }

        // The stable head stays where it is: the next turn sends it again in
        // front of the replayed history. The summarizer sees every other item
        // before the retained suffix.
        let mut stable_head = working;
        let working = stable_head.split_off(stable_head_len(&stable_head, &options.stable_head));
        let CompactionSplit {
            head,
            tail: suffix,
            cut_inside_turn,
        } = split_transcript_for_summarization(&working, retention, images);
        let (summary, strategy) = self
            .build_compaction_summary(
                CompactionSummaryContext {
                    thread_id,
                    turn_id,
                    provider,
                    model,
                    cut_inside_turn,
                },
                &head,
                &working,
                options.preserve_hint.as_deref(),
                cfg.file_backed_dynamic_context,
            )
            .await?;
        // The stored record carries the window it keeps, because those items
        // were persisted before it and replay starts at the latest boundary.
        self.persist_turn_item(
            thread_id,
            turn_id,
            &stored_compaction_record(&summary, &suffix),
        )
        .await?;
        let mut compacted = stable_head;
        compacted.push(build_compaction_record(summary));
        compacted.extend(suffix);
        self.record_compaction_hysteresis(thread_id, estimate_prompt_tokens(&compacted, images));
        let compacted_estimated_tokens = calibrated_prompt_tokens(&compacted, images, calibration);
        let duration_ms = u64::try_from(compaction_started_at.elapsed().as_millis()).ok();
        self.emit(RoderEvent::ContextCompactionRecorded(
            ContextCompactionRecorded {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                original_item_count,
                original_estimated_tokens,
                compacted_item_count: compacted.len() as u64,
                compacted_estimated_tokens,
                file_backed: cfg.file_backed_dynamic_context,
                strategy: Some(strategy),
                pruned_tool_count: Some(pruned_tool_count),
                duration_ms,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
        Ok(compacted)
    }

    async fn emit_compaction_skipped(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        reason: CompactionSkipReason,
        estimated_tokens: u32,
        threshold: Option<u32>,
        pruned_tool_count: Option<u32>,
    ) {
        if matches!(
            reason,
            CompactionSkipReason::BelowThreshold
                | CompactionSkipReason::AlreadyCompactedThisTurn
                | CompactionSkipReason::NothingToCompact
        ) {
            return;
        }
        self.emit(RoderEvent::ContextCompactionSkipped(
            ContextCompactionSkipped {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                reason: reason.as_str().to_string(),
                estimated_tokens,
                threshold,
                pruned_tool_count,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
    }
}
