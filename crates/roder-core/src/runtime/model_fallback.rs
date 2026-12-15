use roder_api::events::{InferenceRoutingDecisionEvent, RoderEvent};
use roder_api::inference::ModelSelection;
use roder_api::inference_routing::{InferenceRoutingDecision, InferenceRoutingSignal};
use roder_api::transcript::TranscriptItem;
use time::OffsetDateTime;

use super::model_fallback_rules::{
    FallbackTrigger, clamp_reasoning_for_candidate, classify_provider_error_for_fallback,
    detect_safety_interruption, detect_unproductive_refusal, pick_fallback_candidate,
    provider_family, prune_refused_round_tail,
};
use super::turn_driver::TurnState;
use super::*;

pub(super) const MAX_MODEL_FALLBACKS_PER_TURN: u32 = 4;

const SIGNAL_AVOID_SELECTION: &str = "avoid_selection";
const SIGNAL_AVOID_PROVIDER: &str = "avoid_provider";
const SIGNAL_AVOID_PROVIDER_FAMILY: &str = "avoid_provider_family";

pub(super) fn exclusion_signals(state: &TurnState) -> Vec<InferenceRoutingSignal> {
    let mut signals = Vec::new();
    for sel in &state.excluded_models {
        signals.push(InferenceRoutingSignal::new(
            SIGNAL_AVOID_SELECTION,
            format!("{}/{}", sel.provider, sel.model),
        ));
    }
    for provider in &state.excluded_providers {
        signals.push(InferenceRoutingSignal::new(
            SIGNAL_AVOID_PROVIDER,
            provider.clone(),
        ));
    }
    for family in &state.excluded_provider_families {
        signals.push(InferenceRoutingSignal::new(
            SIGNAL_AVOID_PROVIDER_FAMILY,
            family.clone(),
        ));
    }
    signals
}

impl Runtime {
    pub(super) async fn try_fallback_after_refusal(
        &self,
        state: &mut TurnState,
        reasoning_text: &str,
        assistant_text: &str,
        round_index: u32,
    ) -> anyhow::Result<bool> {
        if !state.turn_inference_router.is_active() || state.deadline_finalization_requested {
            return Ok(false);
        }
        let trigger =
            if let Some(marker) = detect_safety_interruption(reasoning_text, assistant_text) {
                Some(FallbackTrigger {
                    reason: format!("upstream safety interruption ({marker})"),
                    is_policy_refusal: true,
                    exclude_provider: false,
                })
            } else {
                detect_unproductive_refusal(
                    assistant_text,
                    &state.transcript,
                    state.routing_transcript_start,
                )
                .map(|phrase| FallbackTrigger {
                    reason: format!("model refusal ({phrase})"),
                    is_policy_refusal: true,
                    exclude_provider: false,
                })
            };
        let Some(trigger) = trigger else {
            return Ok(false);
        };
        self.activate_model_fallback(state, trigger, round_index, true)
            .await
    }

    pub(super) async fn try_fallback_after_error(
        &self,
        state: &mut TurnState,
        error_msg: &str,
        round_index: u32,
    ) -> anyhow::Result<bool> {
        // The budget belongs to the task. Changing providers would silently
        // restart it, including after a late tool result rejected with HTTP 400.
        if !state.turn_inference_router.is_active()
            || state.deadline_finalization_requested
            || error_msg.contains("reasoning_deadline_exceeded")
        {
            return Ok(false);
        }
        let trigger = classify_provider_error_for_fallback(error_msg);
        self.activate_model_fallback(state, trigger, round_index, false)
            .await
    }

    async fn activate_model_fallback(
        &self,
        state: &mut TurnState,
        trigger: FallbackTrigger,
        round_index: u32,
        prune_tail: bool,
    ) -> anyhow::Result<bool> {
        if state.model_fallback_attempts >= MAX_MODEL_FALLBACKS_PER_TURN {
            return Ok(false);
        }
        let failed_selection = ModelSelection::roder(state.provider.clone(), state.model.clone());
        if !state.excluded_models.contains(&failed_selection) {
            state.excluded_models.push(failed_selection.clone());
        }
        if trigger.exclude_provider && !state.excluded_providers.contains(&state.provider) {
            state.excluded_providers.push(state.provider.clone());
        }
        if trigger.is_policy_refusal {
            let family = provider_family(&state.provider).to_string();
            if !state.excluded_provider_families.contains(&family) {
                state.excluded_provider_families.push(family);
            }
        }
        if state.routing_candidates.is_none() {
            state.routing_candidates =
                Some(collect_inference_routing_candidates(&self.registry).await);
        }
        let has_images = transcript_has_images(&state.transcript);
        let candidates = state.routing_candidates.as_deref().unwrap_or(&[]);
        let Some(next) = pick_fallback_candidate(
            candidates,
            &state.excluded_models,
            &state.excluded_providers,
            &state.excluded_provider_families,
            has_images,
        ) else {
            return Ok(false);
        };

        let next_selection = next.selection.clone();
        let clamped_reasoning = clamp_reasoning_for_candidate(state.cfg.reasoning.as_deref(), next);
        if prune_tail {
            prune_refused_round_tail(&mut state.transcript, state.routing_transcript_start);
            if state.transcript.len() > state.routing_transcript_start.saturating_add(1) {
                let handoff = TranscriptItem::UserMessage(UserMessage::text(
                    "Model fallback activated after an incomplete response. Disregard any earlier stop or empty-placeholder remarks and complete the original request end-to-end.".to_string(),
                ));
                self.persist_turn_item(&state.req.thread_id, &state.turn_id, &handoff)
                    .await?;
                state.transcript.push(handoff);
            }
        }

        let reason = format!(
            "{}/{} {}; falling back to {}/{}",
            failed_selection.provider,
            failed_selection.model,
            trigger.reason,
            next_selection.provider,
            next_selection.model
        );
        let router_id = state
            .turn_inference_router
            .router_id
            .clone()
            .unwrap_or_else(|| "auto".to_string());
        let mut decision = InferenceRoutingDecision::fallback(router_id, reason);
        decision.selected = Some(next_selection.clone());
        decision.reasoning = clamped_reasoning.clone();
        decision.baseline = Some(failed_selection.clone());

        self.emit(RoderEvent::InferenceRoutingDecision(
            InferenceRoutingDecisionEvent {
                thread_id: state.req.thread_id.clone(),
                turn_id: state.turn_id.clone(),
                round_index,
                default_selection: ModelSelection::roder(
                    state.default_provider.clone(),
                    state.default_model.clone(),
                ),
                selected_selection: next_selection.clone(),
                decision,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;

        state.default_provider = next_selection.provider.clone();
        state.default_model = next_selection.model.clone();
        if state.cfg.reasoning.is_some()
            && let Some(ref clamped) = clamped_reasoning
        {
            state.cfg.reasoning = clamped.level.clone();
        }
        state.provider_stream_retry_attempts = 0;
        state.model_fallback_attempts = state.model_fallback_attempts.saturating_add(1);
        state.forced_round_selection = Some((next_selection, clamped_reasoning));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use roder_api::transcript::{AssistantMessage, ToolCallRecord, ToolResultRecord, UserMessage};

    use super::model_fallback_rules::{
        classify_provider_error_for_fallback, prune_refused_round_tail,
    };
    use super::*;

    #[test]
    fn prune_refused_round_tail_drops_dangling_tool_calls_and_refusal() {
        let tc = |id: &str| {
            TranscriptItem::ToolCall(ToolCallRecord {
                id: id.into(),
                name: "shell".into(),
                arguments: "{}".into(),
            })
        };
        let mut transcript = vec![
            TranscriptItem::UserMessage(UserMessage::text("solve it")),
            tc("call_ok"),
            TranscriptItem::ToolResult(ToolResultRecord {
                id: "call_ok".into(),
                name: Some("shell".into()),
                result: "ok".into(),
                display_payload: None,
                is_error: false,
            }),
            tc("call_dangling"),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "I stopped while still reading and can't continue with it in this session."
                    .into(),
                phase: None,
            }),
        ];
        prune_refused_round_tail(&mut transcript, 0);
        assert_eq!(transcript.len(), 3);
        assert!(matches!(&transcript[1], TranscriptItem::ToolCall(c) if c.id == "call_ok"));
    }

    #[test]
    fn classifies_oauth_expiry_as_provider_exclusion() {
        let trigger = classify_provider_error_for_fallback(
            "Failed to authenticate. API Error: 401 OAuth session expired.",
        );
        assert!(trigger.exclude_provider);
        assert!(!trigger.is_policy_refusal);
        assert!(trigger.reason.starts_with("provider auth failure:"));
    }
}
