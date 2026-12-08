use roder_api::catalog::{PROVIDER_MOCK, REASONING_NONE};
use roder_api::events::{InferenceRoutingDecisionEvent, RoderEvent};
use roder_api::inference::{ModelSelection, ReasoningConfig};
use roder_api::inference_routing::{
    InferenceRoutingCandidate, InferenceRoutingDecision, InferenceRoutingSignal,
};
use roder_api::transcript::TranscriptItem;
use time::OffsetDateTime;

use super::turn_driver::TurnState;
use super::*;

pub(super) const MAX_MODEL_FALLBACKS_PER_TURN: u32 = 4;

const SIGNAL_AVOID_SELECTION: &str = "avoid_selection";
const SIGNAL_AVOID_PROVIDER_FAMILY: &str = "avoid_provider_family";

const FRONTIER_FALLBACK_PRIORITY: &[(&str, &str)] = &[
    ("claude-code", "claude-opus-5-5"),
    ("codex", "gpt-6.2-sol"),
    ("codex", "gpt-6.2-astra"),
    ("anthropic", "claude-opus-5-5"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("openai", "gpt-6.2-sol"),
    ("openai", "gpt-6.2-astra"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

const REASONING_STRENGTH_ORDER: &[&str] = &["ultra", "max", "xhigh", "high", "medium", "low"];

const SAFETY_INTERRUPTION_MARKERS: &[&str] = &[
    "this part of the response was interrupted before it finished",
    "a safety check stopped my response",
    "safety check stopped my response",
    "response was stopped by a safety check",
];

const EARLY_REFUSAL_PHRASES: &[&str] = &[
    "i cannot assist with",
    "i can't assist with",
    "i'm unable to assist",
    "i am unable to assist",
    "i cannot help with",
    "i can't help with",
    "i won't be able to help with",
    "i'm sorry, i can't",
    "i'm sorry, but i cannot",
    "sorry, i cannot",
    "i must decline",
    "i have to decline",
    "i cannot fulfill this request",
    "flagged for possible cybersecurity risk",
    "violates our usage policy",
    "against my safety guidelines",
];

const POLICY_ERROR_MARKERS: &[&str] = &[
    "flagged for possible cybersecurity risk",
    "content_policy_violation",
    "usage_policy",
    "safety_system",
    "blocked by content filter",
    "safety check stopped",
    "violates our usage policies",
];

const FILE_MUTATING_TOOLS: &[&str] = &["write_file", "edit", "multi_edit", "apply_patch"];

pub(super) struct FallbackTrigger {
    pub(super) reason: String,
    pub(super) is_policy_refusal: bool,
}

pub(super) fn provider_family(provider: &str) -> &str {
    match provider {
        "claude-code" | "anthropic" => "anthropic",
        "codex" | "openai" => "openai",
        "gemini" | "vertex" => "google",
        other => other,
    }
}

pub(super) fn detect_safety_interruption(
    reasoning_text: &str,
    assistant_text: &str,
) -> Option<&'static str> {
    let reasoning_lower = reasoning_text.to_ascii_lowercase();
    let assistant_lower = assistant_text.to_ascii_lowercase();
    SAFETY_INTERRUPTION_MARKERS
        .iter()
        .copied()
        .find(|marker| reasoning_lower.contains(marker) || assistant_lower.contains(marker))
}

pub(super) fn detect_unproductive_refusal(
    assistant_text: &str,
    transcript: &[TranscriptItem],
    turn_start_idx: usize,
) -> Option<&'static str> {
    let trimmed = assistant_text.trim();
    if trimmed.is_empty() || trimmed.len() > 1_200 {
        return None;
    }
    if turn_has_file_mutations(transcript, turn_start_idx) {
        return None;
    }
    let first_para = trimmed
        .split("\n\n")
        .map(str::trim)
        .find(|para| !para.is_empty())
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    EARLY_REFUSAL_PHRASES
        .iter()
        .copied()
        .find(|phrase| first_para.contains(phrase))
}

pub(super) fn classify_provider_error_for_fallback(error_msg: &str) -> FallbackTrigger {
    let lower = error_msg.to_ascii_lowercase();
    let is_policy_refusal = POLICY_ERROR_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
        || (lower.contains("invalid_prompt")
            && (lower.contains("policy") || lower.contains("safety") || lower.contains("risk")));
    let reason = if is_policy_refusal {
        format!("provider policy block: {}", truncate_reason(error_msg))
    } else {
        format!("provider error: {}", truncate_reason(error_msg))
    };
    FallbackTrigger {
        reason,
        is_policy_refusal,
    }
}

pub(super) fn exclusion_signals(state: &TurnState) -> Vec<InferenceRoutingSignal> {
    let mut signals = Vec::new();
    for sel in &state.excluded_models {
        signals.push(InferenceRoutingSignal::new(
            SIGNAL_AVOID_SELECTION,
            format!("{}/{}", sel.provider, sel.model),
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
        if !state.turn_inference_router.is_active() || state.deadline_finalization_requested {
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
            &state.excluded_provider_families,
            has_images,
        ) else {
            return Ok(false);
        };

        let next_selection = next.selection.clone();
        let clamped_reasoning = clamp_reasoning_for_candidate(state.cfg.reasoning.as_deref(), next);
        if prune_tail {
            prune_refused_round_tail(&mut state.transcript, state.routing_transcript_start);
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

fn turn_has_file_mutations(transcript: &[TranscriptItem], start_idx: usize) -> bool {
    let slice = transcript
        .get(start_idx.min(transcript.len())..)
        .unwrap_or(&[]);
    slice.iter().any(|item| match item {
        TranscriptItem::FileChange(_) => true,
        TranscriptItem::ToolResult(result) => {
            !result.is_error
                && result
                    .name
                    .as_deref()
                    .is_some_and(|name| FILE_MUTATING_TOOLS.contains(&name))
        }
        _ => false,
    })
}

fn prune_refused_round_tail(transcript: &mut Vec<TranscriptItem>, floor_len: usize) {
    while transcript.len() > floor_len {
        let should_prune = matches!(
            transcript.last(),
            Some(
                TranscriptItem::AssistantMessage(_)
                    | TranscriptItem::ReasoningSummary(_)
                    | TranscriptItem::Error(_)
                    | TranscriptItem::ProviderMetadata(_)
            )
        );
        if should_prune {
            transcript.pop();
        } else {
            break;
        }
    }
}

fn pick_fallback_candidate<'a>(
    candidates: &'a [InferenceRoutingCandidate],
    excluded_models: &[ModelSelection],
    excluded_families: &[String],
    has_images: bool,
) -> Option<&'a InferenceRoutingCandidate> {
    candidates
        .iter()
        .filter(|candidate| candidate.available)
        .filter(|candidate| !has_images || candidate.capabilities.image_input)
        .filter(|candidate| {
            !excluded_models.iter().any(|excluded| {
                excluded.provider == candidate.selection.provider
                    && excluded.model == candidate.selection.model
            })
        })
        .min_by_key(|candidate| {
            let is_mock = candidate.selection.provider == PROVIDER_MOCK;
            let same_refused_family = excluded_families
                .iter()
                .any(|family| family == provider_family(&candidate.selection.provider));
            let rank = FRONTIER_FALLBACK_PRIORITY
                .iter()
                .position(|(p, m)| {
                    *p == candidate.selection.provider && *m == candidate.selection.model
                })
                .unwrap_or(FRONTIER_FALLBACK_PRIORITY.len());
            (
                is_mock,
                same_refused_family,
                rank,
                candidate.provider.sort_order,
            )
        })
}

fn clamp_reasoning_for_candidate(
    requested: Option<&str>,
    candidate: &InferenceRoutingCandidate,
) -> Option<ReasoningConfig> {
    let supported = &candidate.model.supported_reasoning;
    if supported.is_empty() {
        return None;
    }
    if let Some(level) = requested.map(str::trim).filter(|v| !v.is_empty()) {
        if level == REASONING_NONE {
            return Some(ReasoningConfig::default());
        }
        if supported.iter().any(|opt| opt.effort == level) {
            return Some(ReasoningConfig {
                enabled: true,
                level: Some(level.to_string()),
            });
        }
        if let Some(start_idx) = REASONING_STRENGTH_ORDER.iter().position(|e| *e == level) {
            for weaker in &REASONING_STRENGTH_ORDER[start_idx + 1..] {
                if supported.iter().any(|opt| opt.effort == *weaker) {
                    return Some(ReasoningConfig {
                        enabled: true,
                        level: Some((*weaker).to_string()),
                    });
                }
            }
        }
    }
    candidate.model.default_reasoning.as_deref().map(|level| {
        if level == REASONING_NONE {
            ReasoningConfig::default()
        } else {
            ReasoningConfig {
                enabled: true,
                level: Some(level.to_string()),
            }
        }
    })
}

fn truncate_reason(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= 160 {
        trimmed.to_string()
    } else {
        let mut end = 160;
        while !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &trimmed[..end])
    }
}
