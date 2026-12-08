use std::collections::HashSet;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::inference::ModelSelection;
use roder_api::inference_routing::{
    InferenceRoutingCandidate, InferenceRoutingContext, InferenceRoutingDecision,
    InferenceRoutingSignal,
};
use serde_json::json;

use crate::config::LocalInferenceRouterConfig;
use crate::extension::LOCAL_INFERENCE_ROUTER_ID;
use crate::scoring::candidate_rejection;

pub const SIGNAL_AVOID_SELECTION: &str = "avoid_selection";
pub const SIGNAL_AVOID_PROVIDER_FAMILY: &str = "avoid_provider_family";

/// Ordered list of preferred frontier provider/model pairs for zero-config Auto mode.
pub const FRONTIER_PRIORITY: &[(&str, &str)] = &[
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

pub fn provider_family(provider: &str) -> &str {
    match provider {
        "claude-code" | "anthropic" => "anthropic",
        "codex" | "openai" => "openai",
        "gemini" | "vertex" => "google",
        other => other,
    }
}

pub fn route_auto_frontier(
    config: &LocalInferenceRouterConfig,
    context: InferenceRoutingContext,
) -> InferenceRoutingDecision {
    let avoided_selections: HashSet<String> = context
        .signals
        .iter()
        .filter(|signal| signal.key == SIGNAL_AVOID_SELECTION)
        .map(|signal| signal.value.to_ascii_lowercase())
        .collect();
    let avoided_families: HashSet<String> = context
        .signals
        .iter()
        .filter(|signal| signal.key == SIGNAL_AVOID_PROVIDER_FAMILY)
        .map(|signal| signal.value.to_ascii_lowercase())
        .collect();

    let compatible: Vec<&InferenceRoutingCandidate> = context
        .candidates
        .iter()
        .filter(|candidate| candidate_rejection(&context, candidate, None).is_none())
        .collect();

    if compatible.is_empty() {
        return InferenceRoutingDecision::abstain(
            LOCAL_INFERENCE_ROUTER_ID,
            "no compatible authenticated model candidates are available",
        );
    }

    let chosen = select_best_candidate(&compatible, &avoided_selections, &avoided_families)
        .expect("compatible is non-empty");
    let chosen_key = selection_key(&chosen.selection);
    let avoided_family = avoided_families.contains(provider_family(&chosen.selection.provider));

    let reason = if !avoided_selections.is_empty() || !avoided_families.is_empty() {
        format!("auto frontier selected {chosen_key} avoiding prior refusal/failure candidates")
    } else {
        format!("auto frontier selected highest-ranked available model {chosen_key}")
    };

    let mut decision = InferenceRoutingDecision::selected(
        LOCAL_INFERENCE_ROUTER_ID,
        chosen.selection.clone(),
        reason,
    );
    decision.confidence = Some(if avoided_family { 0.6 } else { 0.9 });
    decision.baseline = match (&config.baseline_provider, &config.baseline_model) {
        (Some(provider), Some(model)) => Some(ModelSelection::roder(provider, model)),
        _ => Some(context.default_selection.clone()),
    };
    decision.matched_signals = vec![InferenceRoutingSignal::new("mode", "auto_frontier")];
    decision.metadata = json!({
        "mode": "auto_frontier",
        "providerFamily": provider_family(&chosen.selection.provider),
        "avoidedSelections": avoided_selections.into_iter().collect::<Vec<_>>(),
        "avoidedFamilies": avoided_families.into_iter().collect::<Vec<_>>(),
    });
    decision
}

fn select_best_candidate<'a>(
    compatible: &[&'a InferenceRoutingCandidate],
    avoided_selections: &HashSet<String>,
    avoided_families: &HashSet<String>,
) -> Option<&'a InferenceRoutingCandidate> {
    compatible.iter().copied().min_by_key(|candidate| {
        let key = selection_key(&candidate.selection);
        let is_avoided_selection = avoided_selections.contains(&key);
        let is_avoided_family =
            avoided_families.contains(provider_family(&candidate.selection.provider));
        let is_mock = candidate.selection.provider == PROVIDER_MOCK;
        let rank = frontier_rank(&candidate.selection.provider, &candidate.selection.model);
        (
            is_avoided_selection,
            is_mock,
            is_avoided_family,
            rank,
            candidate.provider.sort_order,
        )
    })
}

fn frontier_rank(provider: &str, model: &str) -> usize {
    FRONTIER_PRIORITY
        .iter()
        .position(|(p, m)| *p == provider && *m == model)
        .unwrap_or(FRONTIER_PRIORITY.len())
}

fn selection_key(selection: &ModelSelection) -> String {
    format!(
        "{}/{}",
        selection.provider.to_ascii_lowercase(),
        selection.model.to_ascii_lowercase()
    )
}

#[cfg(test)]
mod tests {
    use roder_api::inference::{
        InferenceCapabilities, InferenceProviderMetadata, ModelDescriptor, RuntimeProfile,
    };
    use roder_api::inference_routing::{
        InferenceRoutingOutcome, InferenceRoutingToolSummary, InferenceRoutingTranscriptSummary,
    };

    use super::*;

    fn mk_candidate(
        provider: &str,
        model: &str,
        available: bool,
        image_input: bool,
    ) -> InferenceRoutingCandidate {
        let mut meta = InferenceProviderMetadata::local(provider);
        meta.auth_configured = Some(available);
        let desc = ModelDescriptor {
            id: model.to_string(),
            name: model.to_string(),
            context_window: Some(500_000),
            default_reasoning: Some("high".to_string()),
            supported_reasoning: Vec::new(),
        };
        let caps = InferenceCapabilities {
            image_input,
            ..InferenceCapabilities::coding_agent_default()
        };
        if available {
            InferenceRoutingCandidate::available(
                ModelSelection::roder(provider, model),
                meta,
                desc,
                caps,
            )
        } else {
            InferenceRoutingCandidate::unavailable(
                ModelSelection::roder(provider, model),
                meta,
                desc,
                caps,
                "not configured",
            )
        }
    }

    fn mk_context(
        candidates: Vec<InferenceRoutingCandidate>,
        signals: Vec<InferenceRoutingSignal>,
        has_image_input: bool,
    ) -> InferenceRoutingContext {
        InferenceRoutingContext {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            round_index: 0,
            runtime_profile: RuntimeProfile::NonInteractive,
            default_selection: ModelSelection::roder("claude-code", "claude-opus-5-5"),
            requested_selection: None,
            phase: None,
            transcript: InferenceRoutingTranscriptSummary {
                has_image_input,
                approximate_tokens: Some(1_000),
                ..InferenceRoutingTranscriptSummary::default()
            },
            tools: InferenceRoutingToolSummary {
                requires_tool_calls: true,
                ..InferenceRoutingToolSummary::default()
            },
            candidates,
            signals,
            prior_failures: 0,
            prior_escalations: 0,
            estimated_input_tokens: Some(1_000),
        }
    }

    #[test]
    fn picks_highest_ranked_authenticated_frontier_model() {
        let cfg = LocalInferenceRouterConfig::auto_frontier(
            "claude-code".to_string(),
            "claude-opus-5-5".to_string(),
        );
        let ctx = mk_context(
            vec![
                mk_candidate("mock", "mock", true, true),
                mk_candidate("codex", "gpt-6.2-sol", true, true),
                mk_candidate("claude-code", "claude-opus-5-5", true, true),
            ],
            Vec::new(),
            false,
        );

        let decision = route_auto_frontier(&cfg, ctx);
        assert_eq!(decision.outcome, InferenceRoutingOutcome::Selected);
        let sel = decision.selected.unwrap();
        assert_eq!(sel.provider, "claude-code");
        assert_eq!(sel.model, "claude-opus-5-5");
    }

    #[test]
    fn honors_avoid_selection_and_avoid_provider_family_signals() {
        let cfg = LocalInferenceRouterConfig::auto_frontier(
            "claude-code".to_string(),
            "claude-opus-5-5".to_string(),
        );
        let ctx = mk_context(
            vec![
                mk_candidate("claude-code", "claude-opus-5-5", true, true),
                mk_candidate("anthropic", "claude-opus-5-5", true, true),
                mk_candidate("codex", "gpt-6.2-sol", true, true),
            ],
            vec![
                InferenceRoutingSignal::new(SIGNAL_AVOID_SELECTION, "claude-code/claude-opus-5-5"),
                InferenceRoutingSignal::new(SIGNAL_AVOID_PROVIDER_FAMILY, "anthropic"),
            ],
            false,
        );

        let decision = route_auto_frontier(&cfg, ctx);
        assert_eq!(decision.outcome, InferenceRoutingOutcome::Selected);
        let sel = decision.selected.unwrap();
        assert_eq!(sel.provider, "codex");
        assert_eq!(sel.model, "gpt-6.2-sol");
    }

    #[test]
    fn filters_out_candidates_missing_image_input_when_images_present() {
        let cfg = LocalInferenceRouterConfig::auto_frontier(
            "claude-code".to_string(),
            "claude-opus-5-5".to_string(),
        );
        let ctx = mk_context(
            vec![
                mk_candidate("claude-code", "claude-opus-5-5", true, false),
                mk_candidate("codex", "gpt-6.2-sol", true, true),
            ],
            Vec::new(),
            true,
        );

        let decision = route_auto_frontier(&cfg, ctx);
        let sel = decision.selected.unwrap();
        assert_eq!(sel.provider, "codex");
        assert_eq!(sel.model, "gpt-6.2-sol");
    }
}
