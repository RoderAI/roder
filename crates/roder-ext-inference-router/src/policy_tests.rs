use std::collections::HashMap;

use crate::config::{InferenceRouterProfileConfig, InferenceRouterTierConfig};
use roder_api::inference::{
    InferenceCapabilities, InferenceProviderMetadata, ModelDescriptor, ReasoningEffortDescriptor,
    RuntimeProfile, SpeedPolicyPhase,
};
use roder_api::inference_routing::{
    InferenceRoutingCandidate, InferenceRoutingOutcome, InferenceRoutingToolSummary,
    InferenceRoutingTranscriptSummary,
};

use super::*;

#[test]
fn route_uses_simple_tier_for_routine_intent() {
    let config = test_config();
    let decision = route(&config, test_context("please fix a typo", false, 0));

    assert_eq!(decision.outcome, InferenceRoutingOutcome::Selected);
    assert_eq!(decision.selected.unwrap().model, "fast");
    assert_eq!(decision.reasoning.unwrap().level.as_deref(), Some("low"));
    assert!(
        decision
            .cost_delta
            .as_ref()
            .is_some_and(|delta| delta.estimated_savings_usd > 0.0)
    );
}

#[test]
fn route_escalates_risk_floor() {
    let config = test_config();
    let decision = route(
        &config,
        test_context("review auth token permission bug", false, 0),
    );

    assert_eq!(decision.outcome, InferenceRoutingOutcome::Escalated);
    assert_eq!(decision.selected.unwrap().model, "strong");
    assert_eq!(decision.metadata["tier"], "strong");
}

#[test]
fn route_abstains_when_tier_candidate_is_incompatible() {
    let config = test_config();
    let mut context = test_context("fix a typo", false, 0);
    context.candidates[0].model.context_window = Some(10);
    let decision = route(&config, context);

    assert_eq!(decision.outcome, InferenceRoutingOutcome::Abstained);
    assert!(decision.reason.contains("context window"));
}

fn test_config() -> LocalInferenceRouterConfig {
    LocalInferenceRouterConfig {
        enabled: true,
        profile: Some("coding".to_string()),
        objective: Some("cost".to_string()),
        tiers: HashMap::from([
            (
                "simple".to_string(),
                InferenceRouterTierConfig {
                    provider: Some("mock".to_string()),
                    model: Some("fast".to_string()),
                    reasoning: Some("low".to_string()),
                },
            ),
            (
                "strong".to_string(),
                InferenceRouterTierConfig {
                    provider: Some("mock".to_string()),
                    model: Some("strong".to_string()),
                    reasoning: Some("high".to_string()),
                },
            ),
        ]),
        profiles: HashMap::from([(
            "coding".to_string(),
            InferenceRouterProfileConfig {
                default_tier: Some("simple".to_string()),
                simple_tier: Some("simple".to_string()),
                strong_tier: Some("strong".to_string()),
                risk_floor_tier: Some("strong".to_string()),
                risk_floors: HashMap::from([("security".to_string(), "strong".to_string())]),
                ..InferenceRouterProfileConfig::default()
            },
        )]),
        prices: HashMap::from([
            (
                "mock/fast".to_string(),
                InferenceRouterPriceConfig {
                    input_per_million: Some(0.10),
                    output_per_million: Some(0.40),
                    cached_input_per_million: None,
                },
            ),
            (
                "mock/strong".to_string(),
                InferenceRouterPriceConfig {
                    input_per_million: Some(2.00),
                    output_per_million: Some(8.00),
                    cached_input_per_million: None,
                },
            ),
        ]),
        ..LocalInferenceRouterConfig::default()
    }
}

fn test_context(text: &str, image: bool, failures: u32) -> InferenceRoutingContext {
    InferenceRoutingContext {
        thread_id: "thread".to_string(),
        turn_id: "turn".to_string(),
        round_index: 0,
        runtime_profile: RuntimeProfile::Interactive,
        default_selection: ModelSelection::roder("mock", "strong"),
        requested_selection: None,
        phase: Some(SpeedPolicyPhase::Execution),
        transcript: InferenceRoutingTranscriptSummary {
            has_image_input: image,
            latest_user_message_preview: Some(text.to_string()),
            approximate_tokens: Some(100),
            ..InferenceRoutingTranscriptSummary::default()
        },
        tools: InferenceRoutingToolSummary::default(),
        candidates: vec![
            candidate("fast", false, "low"),
            candidate("strong", true, "high"),
        ],
        signals: Vec::new(),
        prior_failures: failures,
        prior_escalations: 0,
        estimated_input_tokens: Some(100),
    }
}

fn candidate(model: &str, image_input: bool, reasoning: &str) -> InferenceRoutingCandidate {
    InferenceRoutingCandidate::available(
        ModelSelection::roder("mock", model),
        InferenceProviderMetadata::local("mock"),
        ModelDescriptor {
            id: model.to_string(),
            name: model.to_string(),
            context_window: Some(128_000),
            default_reasoning: Some(reasoning.to_string()),
            supported_reasoning: vec![ReasoningEffortDescriptor {
                effort: reasoning.to_string(),
                description: reasoning.to_string(),
            }],
        },
        InferenceCapabilities {
            image_input,
            ..InferenceCapabilities::coding_agent_default()
        },
    )
}
