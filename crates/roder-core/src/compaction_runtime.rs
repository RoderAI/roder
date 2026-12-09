use std::collections::HashMap;

use futures::StreamExt;
use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::{
    AgentInferenceRequest, InferenceEvent, InferenceTurnContext, InstructionBundle, MessageDelta,
    ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints, RuntimeProfile,
};
use roder_api::tools::ToolChoice;
use roder_api::transcript::{TranscriptItem, UserMessage};
use std::sync::Mutex;

use crate::compaction::{
    CompactionOptions, PromptCalibration, accept_llm_compaction_summary,
    build_compaction_summary_prompt, build_compaction_verify_prompt, estimate_prompt_tokens,
};
use crate::runtime::Runtime;

#[derive(Default)]
pub(crate) struct CompactionState {
    /// Plain estimate of the window the last compaction left; `None` until
    /// the thread compacts.
    tokens: Option<u32>,
    generation: u64,
    calibration: Option<ModelCalibration>,
}

/// A calibration and the model whose reported tokens it was measured from.
/// Another model has its own tokenizer, instructions and tool schemas.
struct ModelCalibration {
    provider: String,
    model: String,
    calibration: PromptCalibration,
}

impl ModelCalibration {
    fn for_model(&self, provider: &str, model: &str) -> Option<PromptCalibration> {
        (self.provider == provider && self.model == model).then_some(self.calibration)
    }
}

impl Runtime {
    pub(crate) fn record_compaction_hysteresis(&self, thread_id: &ThreadId, trigger_tokens: u32) {
        if let Ok(mut state) = self.compaction_hysteresis.lock() {
            let state = state.entry(thread_id.clone()).or_default();
            state.tokens = Some(trigger_tokens);
            state.generation = state.generation.wrapping_add(1);
            if let Some(calibrated) = &mut state.calibration {
                calibrated.calibration.mark_compacted();
            }
        }
    }

    /// Anchors the thread's prompt estimate on the usage a completed sampling
    /// request to `provider`/`model` reported for a transcript the plain
    /// estimate put at `estimated`.
    pub(crate) fn observe_prompt_usage(
        &self,
        thread_id: &ThreadId,
        provider: &str,
        model: &str,
        estimated: u32,
        usage: &roder_api::inference::TokenUsage,
    ) {
        if let Ok(mut state) = self.compaction_hysteresis.lock() {
            let state = state.entry(thread_id.clone()).or_default();
            let previous = state
                .calibration
                .as_ref()
                .and_then(|calibrated| calibrated.for_model(provider, model));
            if let Some(calibration) = PromptCalibration::observe(previous, estimated, usage) {
                state.calibration = Some(ModelCalibration {
                    provider: provider.to_string(),
                    model: model.to_string(),
                    calibration,
                });
            }
        }
    }

    /// The thread's calibration when it was measured from `provider`/`model`.
    pub(crate) fn prompt_calibration(
        &self,
        thread_id: &ThreadId,
        provider: &str,
        model: &str,
    ) -> Option<PromptCalibration> {
        self.compaction_hysteresis.lock().ok().and_then(|state| {
            state
                .get(thread_id)?
                .calibration
                .as_ref()?
                .for_model(provider, model)
        })
    }

    pub(crate) fn compaction_hysteresis_baseline(&self, thread_id: &ThreadId) -> Option<u32> {
        self.compaction_hysteresis
            .lock()
            .ok()
            .and_then(|state| state.get(thread_id).and_then(|state| state.tokens))
    }

    pub(crate) fn compaction_generation(&self, thread_id: &ThreadId) -> u64 {
        self.compaction_hysteresis
            .lock()
            .ok()
            .and_then(|state| state.get(thread_id).map(|state| state.generation))
            .unwrap_or(0)
    }

    pub(crate) fn compaction_options_for_turn(
        &self,
        thread_id: &ThreadId,
        allow_repeat: bool,
    ) -> CompactionOptions {
        CompactionOptions {
            allow_repeat,
            force: false,
            hysteresis_baseline: self.compaction_hysteresis_baseline(thread_id),
            calibration: None,
            preserve_hint: None,
            turn_prompt: None,
            stable_head: Vec::new(),
        }
    }

    pub async fn force_compact_thread(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        preserve_hint: Option<String>,
    ) -> anyhow::Result<ForceCompactOutcome> {
        let _thread_admission = self.thread_admission(thread_id).await;
        let cfg = self.status().await;
        let selection = self
            .parent_model_selection_for_subagents(thread_id, turn_id)
            .await;
        let provider = selection
            .as_ref()
            .map(|selection| selection.provider.clone())
            .unwrap_or(cfg.default_provider.clone());
        let model = selection
            .as_ref()
            .map(|selection| selection.model.clone())
            .unwrap_or(cfg.default_model.clone());
        let (transcript, last_turn) = self.transcript_for_force_compact(thread_id).await?;
        let turn_id = last_turn.as_ref().unwrap_or(turn_id);
        if transcript.is_empty() {
            return Ok(ForceCompactOutcome {
                compacted: false,
                reason: Some("empty_transcript".to_string()),
                estimated_tokens_before: 0,
                estimated_tokens_after: 0,
            });
        }
        let images = self.tool_images(&provider, &model);
        let estimated_before = estimate_prompt_tokens(&transcript, images);
        // Manual compaction runs only on an idle task. A second sampling
        // request against a snapshot taken during tool execution can omit
        // effects that complete before the boundary is committed.
        if self.active_turn_for_thread(thread_id).await.is_some() {
            return Ok(ForceCompactOutcome {
                compacted: false,
                reason: Some("turn_active".into()),
                estimated_tokens_before: estimated_before,
                estimated_tokens_after: estimated_before,
            });
        }

        let compacted = self
            .compact_transcript_if_needed(
                thread_id,
                turn_id,
                &provider,
                &model,
                transcript,
                CompactionOptions {
                    allow_repeat: true,
                    force: true,
                    hysteresis_baseline: None,
                    calibration: None,
                    preserve_hint: preserve_hint.filter(|text| !text.trim().is_empty()),
                    turn_prompt: None,
                    stable_head: Vec::new(),
                },
            )
            .await?;
        let estimated_after = estimate_prompt_tokens(&compacted, images);
        Ok(ForceCompactOutcome {
            compacted: estimated_after < estimated_before
                || compacted
                    .iter()
                    .any(crate::compaction::is_compaction_boundary),
            reason: None,
            estimated_tokens_before: estimated_before,
            estimated_tokens_after: estimated_after,
        })
    }

    /// Stored history as the next turn replays it, and the turn it ends in.
    ///
    /// The summary is stored at the end of that turn, whatever turn the
    /// caller named: replay reads turns in the order they started, so a record
    /// stored under an earlier turn id (clients reuse one for `/compact`)
    /// would be followed by turns it already covers, and one stored under a
    /// new id would come after the result that closes a call the last turn
    /// left unanswered.
    async fn transcript_for_force_compact(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<(Vec<TranscriptItem>, Option<TurnId>)> {
        let Some(store) = &self.thread_store else {
            return Ok((Vec::new(), None));
        };
        let Some(snapshot) = store.load_thread(thread_id).await? else {
            return Ok((Vec::new(), None));
        };
        let last_turn = snapshot.turns.last().map(|turn| turn.turn_id.clone());
        let mut out = Vec::new();
        for turn in snapshot.turns {
            out.extend(crate::transcript::context_blocks_first(turn.items));
        }
        Ok((
            crate::compaction::trim_to_last_compaction_boundary(out),
            last_turn,
        ))
    }

    pub(crate) async fn summarize_compaction_head(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        head: &[TranscriptItem],
        preserve_hint: Option<&str>,
    ) -> anyhow::Result<Option<String>> {
        if head.is_empty() {
            return Ok(None);
        }
        // Prefer a full-head LLM snapshot. If the summary request itself hits
        // the provider prompt limit, halve the input from the middle (user
        // messages and the newest items stay) and retry, then fall back to a
        // deterministic summary.
        const MAX_SUMMARY_FIT_ATTEMPTS: u32 = 3;
        let mut summary_head = head.to_vec();
        let mut omitted: Option<String> = None;
        let mut target_chars = crate::compaction::summary_input_len(head);
        let mut fit_attempts = 0;
        let draft = loop {
            let prompt =
                build_compaction_summary_prompt(&summary_head, preserve_hint, omitted.as_deref());
            if let Some(window) = self
                .status()
                .await
                .custom_chat_providers
                .get(provider)
                .and_then(|custom| custom.context_window)
                && u32::try_from(prompt.len().div_ceil(4))
                    .unwrap_or(u32::MAX)
                    .saturating_add(256)
                    >= crate::runtime::custom_chat_prompt_limit(window)
            {
                // Never summarize only a suffix of history solely because the
                // model window is small; deterministic fallback sees all items.
                return Ok(None);
            }
            match self
                .run_compaction_summary_inference(thread_id, turn_id, provider, model, prompt)
                .await
            {
                Ok(draft) => break draft,
                Err(err)
                    if crate::compaction::is_context_limit_failure_message(&err.to_string()) =>
                {
                    if self
                        .status()
                        .await
                        .custom_chat_providers
                        .contains_key(provider)
                    {
                        // Deterministic fallback summarizes the full head.
                        return Ok(None);
                    }
                    fit_attempts += 1;
                    target_chars /= 2;
                    // Always fit from the original head so the counts of what
                    // was left out stay exact across attempts.
                    let Some(fitted) = (fit_attempts <= MAX_SUMMARY_FIT_ATTEMPTS)
                        .then(|| crate::compaction::fit_summary_head(head, target_chars))
                        .flatten()
                    else {
                        return Ok(None);
                    };
                    summary_head = fitted.items;
                    omitted = Some(fitted.omitted);
                    continue;
                }
                Err(_) => {
                    // Non-context failures already fall through to deterministic
                    // summaries via Ok(None) below when the provider returns empty.
                    return Ok(None);
                }
            }
        };
        let Some(draft) = draft else {
            return Ok(None);
        };
        let images = self.tool_images(provider, model);
        if !accept_llm_compaction_summary(head, &draft, images) {
            return Ok(None);
        }
        let verified = match self
            .run_compaction_summary_inference(
                thread_id,
                turn_id,
                provider,
                model,
                build_compaction_verify_prompt(&draft),
            )
            .await
        {
            Ok(Some(text)) => text,
            Ok(None) | Err(_) => draft.clone(),
        };
        if accept_llm_compaction_summary(head, &verified, images) {
            Ok(Some(verified))
        } else if accept_llm_compaction_summary(head, &draft, images) {
            Ok(Some(draft))
        } else {
            Ok(None)
        }
    }

    async fn run_compaction_summary_inference(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        prompt: String,
    ) -> anyhow::Result<Option<String>> {
        let engine = self.engine_for(provider)?;
        let request = AgentInferenceRequest {
            model: ModelSelection::roder(provider, model),
            instructions: InstructionBundle {
                system: Some(
                    "You compress conversation history into durable state snapshots.".to_string(),
                ),
                developer: None,
                developer_context: None,
            },
            transcript: vec![TranscriptItem::UserMessage(UserMessage::text(prompt))],
            tools: Vec::new(),
            tool_choice: ToolChoice::None,
            reasoning: ReasoningConfig::default(),
            output: OutputConfig::default(),
            runtime: RuntimeHints {
                profile: RuntimeProfile::Interactive,
                ..RuntimeHints::default()
            },
            metadata: serde_json::json!({ "roderCompactionSummary": true }),
        };
        let ctx = InferenceTurnContext {
            thread_id,
            turn_id,
            tool_executor: None,
        };
        let mut stream = engine.stream_turn(ctx, request).await?;
        let mut text = String::new();
        let mut completed = false;
        while let Some(event) = stream.next().await {
            match event? {
                InferenceEvent::MessageDelta(MessageDelta { text: delta, .. }) => {
                    text.push_str(&delta)
                }
                InferenceEvent::Failed(failure) => {
                    if crate::compaction::is_context_limit_failure_message(&failure.message) {
                        anyhow::bail!("{}", failure.message);
                    }
                    // Non-context provider failures should not abort the parent
                    // turn compaction path — fall back to deterministic summary.
                    return Ok(None);
                }
                InferenceEvent::Completed(_) => {
                    completed = true;
                    break;
                }
                _ => {}
            }
        }
        if !completed || text.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(text.trim().to_string()))
        }
    }
}

#[derive(Debug, Clone)]
pub struct ForceCompactOutcome {
    pub compacted: bool,
    pub reason: Option<String>,
    pub estimated_tokens_before: u32,
    pub estimated_tokens_after: u32,
}

pub(crate) fn compaction_hysteresis_state() -> Mutex<HashMap<ThreadId, CompactionState>> {
    Mutex::new(HashMap::new())
}
