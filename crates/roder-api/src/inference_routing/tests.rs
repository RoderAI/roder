use super::*;
use crate::inference::{ProviderAuthType, ReasoningEffortDescriptor};

#[test]
fn routing_context_serializes_camel_case_fields() {
    let context = InferenceRoutingContext {
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        round_index: 2,
        runtime_profile: RuntimeProfile::Interactive,
        default_selection: ModelSelection::roder("openai", "gpt-5.4"),
        requested_selection: None,
        phase: Some(SpeedPolicyPhase::Verification),
        transcript: InferenceRoutingTranscriptSummary {
            item_count: 3,
            has_image_input: true,
            latest_user_message_preview: Some("review auth changes".to_string()),
            ..InferenceRoutingTranscriptSummary::default()
        },
        tools: InferenceRoutingToolSummary {
            available_count: 8,
            requires_tool_calls: true,
            ..InferenceRoutingToolSummary::default()
        },
        candidates: vec![candidate("openai", "gpt-5.4")],
        signals: vec![InferenceRoutingSignal::new("phase", "verification")],
        prior_failures: 1,
        prior_escalations: 0,
        estimated_input_tokens: Some(4096),
    };

    let value = serde_json::to_value(&context).expect("serialize context");

    assert_eq!(value["threadId"], "thread-1");
    assert_eq!(value["turnId"], "turn-1");
    assert_eq!(value["roundIndex"], 2);
    assert_eq!(value["defaultSelection"]["provider"], "openai");
    assert_eq!(value["phase"], "verification");
    assert_eq!(value["transcript"]["hasImageInput"], true);
    assert_eq!(
        value["transcript"]["latestUserMessagePreview"],
        "review auth changes"
    );
    assert_eq!(value["tools"]["requiresToolCalls"], true);
    assert_eq!(value["estimatedInputTokens"], 4096);
    assert_eq!(value["candidates"][0]["selection"]["model"], "gpt-5.4");
}

#[test]
fn routing_decision_serializes_selected_abstain_and_fallback() {
    let selected = InferenceRoutingDecision {
        reasoning: Some(ReasoningConfig {
            enabled: true,
            level: Some("low".to_string()),
        }),
        confidence: Some(0.82),
        matched_signals: vec![InferenceRoutingSignal::new("intent", "file_lookup")],
        baseline: Some(ModelSelection::roder("openai", "gpt-5.4")),
        ..InferenceRoutingDecision::selected(
            "local-router",
            ModelSelection::roder("openai", "gpt-5.4-mini"),
            "routine lookup",
        )
    };
    let selected_value = serde_json::to_value(selected).expect("serialize selected decision");

    assert_eq!(selected_value["routerId"], "local-router");
    assert_eq!(selected_value["outcome"], "selected");
    assert_eq!(selected_value["selected"]["model"], "gpt-5.4-mini");
    assert_eq!(selected_value["reasoning"]["level"], "low");
    assert_eq!(selected_value["matchedSignals"][0]["key"], "intent");

    let abstain = serde_json::to_value(InferenceRoutingDecision::abstain(
        "local-router",
        "no safe candidate",
    ))
    .expect("serialize abstain decision");
    assert_eq!(abstain["outcome"], "abstained");
    assert_eq!(abstain["reason"], "no safe candidate");
    assert!(abstain.get("selected").is_none());

    let fallback = serde_json::to_value(InferenceRoutingDecision::fallback(
        "local-router",
        "invalid router decision",
    ))
    .expect("serialize fallback decision");
    assert_eq!(fallback["outcome"], "fallback");
    assert_eq!(fallback["reason"], "invalid router decision");
}

#[test]
fn routing_option_descriptor_round_trips_with_selection_mode() {
    let option = InferenceRoutingOptionDescriptor {
        profile: Some("coding".to_string()),
        objective: Some("minimize latency without losing code quality".to_string()),
        reasoning: Some("low".to_string()),
        metadata: serde_json::json!({ "source": "test" }),
        ..InferenceRoutingOptionDescriptor::selectable(
            "local-router:coding",
            "Auto: Coding",
            "local-router",
            ModelSelection::roder("codex", "gpt-5.5"),
        )
    };

    let value = serde_json::to_value(&option).expect("serialize routing option");

    assert_eq!(value["id"], "local-router:coding");
    assert_eq!(value["label"], "Auto: Coding");
    assert_eq!(value["routerId"], "local-router");
    assert_eq!(value["baseline"]["provider"], "codex");
    assert_eq!(value["baseline"]["model"], "gpt-5.5");
    assert_eq!(value["profile"], "coding");
    assert_eq!(
        value["objective"],
        "minimize latency without losing code quality"
    );
    assert_eq!(value["reasoning"], "low");
    assert_eq!(value["available"], true);

    let round_trip: InferenceRoutingOptionDescriptor =
        serde_json::from_value(value).expect("deserialize routing option");
    assert_eq!(round_trip, option);

    assert_eq!(
        round_trip.selection_mode(),
        ModelSelectionMode::Auto {
            option_id: "local-router:coding".to_string(),
            router_id: "local-router".to_string(),
            label: "Auto: Coding".to_string(),
            baseline: ModelSelection::roder("codex", "gpt-5.5"),
            profile: Some("coding".to_string()),
            reasoning: Some("low".to_string()),
        }
    );
}

fn candidate(provider: &str, model: &str) -> InferenceRoutingCandidate {
    InferenceRoutingCandidate::available(
        ModelSelection::roder(provider, model),
        InferenceProviderMetadata {
            name: provider.to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("API key".to_string()),
            auth_configured: Some(true),
            recommended: true,
            sort_order: 10,
        },
        ModelDescriptor {
            id: model.to_string(),
            name: model.to_string(),
            context_window: Some(128_000),
            default_reasoning: Some("medium".to_string()),
            supported_reasoning: vec![ReasoningEffortDescriptor {
                effort: "low".to_string(),
                description: "Low".to_string(),
            }],
        },
        InferenceCapabilities::coding_agent_default(),
    )
}
