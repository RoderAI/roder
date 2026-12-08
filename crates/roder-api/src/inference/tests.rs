use super::*;
use crate::extension::InferenceEngineId;
use crate::reliability::ReliabilityRequestPolicy;

#[test]
fn finish_reason_mapping_normalizes_known_stop_reasons() {
    assert_eq!(finish_reason_from_stop_reason("end_turn"), "stop");
    assert_eq!(finish_reason_from_stop_reason("stop"), "stop");
    assert_eq!(finish_reason_from_stop_reason("stop_sequence"), "stop");
    assert_eq!(finish_reason_from_stop_reason("max_tokens"), "length");
    assert_eq!(finish_reason_from_stop_reason("length"), "length");
    assert_eq!(finish_reason_from_stop_reason("tool_use"), "toolUse");
    assert_eq!(finish_reason_from_stop_reason("tool_calls"), "toolUse");
    assert_eq!(
        finish_reason_from_stop_reason("content_filter"),
        "contentFilter"
    );
    assert_eq!(finish_reason_from_stop_reason("refusal"), "refusal");
    assert_eq!(finish_reason_from_stop_reason("pause_turn"), "pause_turn");
}

#[test]
fn context_tokens_override_total_for_context_window_and_latest_wins() {
    let single = TokenUsage::new(100, 20, 120);
    assert_eq!(single.context_window_tokens(), 120);

    let mut turn = TokenUsage::new(900, 50, 950).with_context_tokens(Some(480));
    assert_eq!(turn.context_window_tokens(), 480);

    turn.add_assign(&TokenUsage::new(10, 1, 11));
    assert_eq!(turn.context_tokens, Some(480));
    turn.add_assign(&TokenUsage::new(500, 5, 505).with_context_tokens(Some(505)));
    assert_eq!(turn.context_tokens, Some(505));
    assert_eq!(turn.total_tokens, 1_466);

    let wire = serde_json::to_value(TokenUsage::new(1, 1, 2)).unwrap();
    assert!(wire.get("context_tokens").is_none());
}

#[test]
fn token_usage_accumulates_cache_creation_prompt_tokens() {
    let mut usage = TokenUsage::new(100, 10, 110)
        .with_cached_prompt_tokens(80)
        .with_cache_creation_prompt_tokens(15);
    usage.add_assign(
        &TokenUsage::new(50, 5, 55)
            .with_cached_prompt_tokens(40)
            .with_cache_creation_prompt_tokens(10),
    );

    assert_eq!(usage.prompt_tokens, 150);
    assert_eq!(usage.cached_prompt_tokens, 120);
    assert_eq!(usage.cache_creation_prompt_tokens, 25);
    assert!(!usage.is_empty());

    let creation_only = TokenUsage {
        cache_creation_prompt_tokens: 1,
        ..TokenUsage::default()
    };
    assert!(!creation_only.is_empty());
}

#[test]
fn service_tier_fields_default_when_absent_from_older_payloads() {
    let hints: RuntimeHints = serde_json::from_value(serde_json::json!({
        "trace_id": null,
        "prompt_cache_key": null,
        "auto_compact_token_limit": null
    }))
    .unwrap();
    assert_eq!(hints.service_tier, None);
    assert!(
        serde_json::to_value(&hints)
            .unwrap()
            .get("service_tier")
            .is_none()
    );

    let usage: TokenUsage = serde_json::from_value(serde_json::json!({
        "prompt_tokens": 1,
        "completion_tokens": 2,
        "total_tokens": 3
    }))
    .unwrap();
    assert_eq!(usage.service_tier, None);
    assert_eq!(usage.reasoning_tokens, 0);
    assert_eq!(hints.prompt_cache_retention, None);
}

#[test]
fn token_usage_accumulates_reasoning_tokens_and_retention_roundtrips() {
    let mut usage = TokenUsage::new(100, 25, 125).with_reasoning_tokens(12);
    usage.add_assign(&TokenUsage::new(50, 15, 65).with_reasoning_tokens(80));
    assert_eq!(usage.reasoning_tokens, 27);
    assert!(!usage.is_empty());

    let hints = RuntimeHints {
        prompt_cache_retention: Some("24h".into()),
        ..RuntimeHints::default()
    };
    let json = serde_json::to_value(&hints).unwrap();
    assert_eq!(json["prompt_cache_retention"], "24h");
    let decoded: RuntimeHints = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.prompt_cache_retention.as_deref(), Some("24h"));
}

#[test]
fn token_usage_keeps_the_most_recently_reported_service_tier() {
    let mut usage = TokenUsage::new(10, 1, 11).with_service_tier(Some("priority".into()));
    usage.add_assign(&TokenUsage::new(10, 1, 11));
    assert_eq!(usage.service_tier.as_deref(), Some("priority"));
    usage.add_assign(&TokenUsage::new(10, 1, 11).with_service_tier(Some("default".into())));
    assert_eq!(usage.service_tier.as_deref(), Some("default"));
}

#[test]
fn inference_speed_policy_decision_serializes_runtime_metadata() {
    let decision = SpeedPolicyDecision {
        phase: SpeedPolicyPhase::Verification,
        desired_reasoning: "high".to_string(),
        applied_reasoning: Some("high".to_string()),
        supported: true,
    };
    let hints = RuntimeHints {
        speed_policy: Some(decision),
        ..RuntimeHints::default()
    };

    let json = serde_json::to_value(hints).unwrap();
    assert_eq!(
        json.get("speed_policy")
            .and_then(|value| value.get("phase"))
            .and_then(serde_json::Value::as_str),
        Some("verification")
    );
    assert_eq!(
        json.get("speed_policy")
            .and_then(|value| value.get("desiredReasoning"))
            .and_then(serde_json::Value::as_str),
        Some("high")
    );
    assert_eq!(
        json.get("speed_policy")
            .and_then(|value| value.get("appliedReasoning"))
            .and_then(serde_json::Value::as_str),
        Some("high")
    );
}

#[test]
fn inference_reliability_policy_serializes_runtime_metadata() {
    let hints = RuntimeHints {
        reliability: Some(ReliabilityRequestPolicy::default()),
        ..RuntimeHints::default()
    };

    let json = serde_json::to_value(hints).unwrap();
    assert_eq!(
        json.get("reliability")
            .and_then(|value| value.get("providerRetryMaxAttempts"))
            .and_then(serde_json::Value::as_u64),
        Some(3)
    );
    assert_eq!(
        json.get("reliability")
            .and_then(|value| value.get("retryEmptyProviderBody"))
            .and_then(serde_json::Value::as_bool),
        Some(true)
    );
}

#[test]
fn tool_search_config_serializes_provider_native_request() {
    let config = ToolSearchConfig {
        mode: ToolSearchMode::ProviderNative,
        max_catalog_items: Some(200),
        include_mcp: true,
        include_skills: false,
        fallback_to_explicit_tools: true,
        provider_variant: ToolSearchProviderVariant::Bm25,
    };

    let value = serde_json::to_value(&config).unwrap();

    assert_eq!(value["mode"], "provider_native");
    assert_eq!(value["maxCatalogItems"], 200);
    assert_eq!(value["includeMcp"], true);
    assert_eq!(value["includeSkills"], false);
    assert_eq!(value["providerVariant"], "bm25");
    assert!(config.is_provider_native_requested());
}

#[test]
fn explicit_tool_search_config_preserves_current_default() {
    let config = ToolSearchConfig::default();

    assert_eq!(config.mode, ToolSearchMode::Explicit);
    assert!(!config.is_provider_native_requested());
    assert!(config.fallback_to_explicit_tools);
}

#[test]
fn tool_search_effective_mode_resolution_covers_fallback_matrix() {
    let explicit = ToolSearchConfig::explicit();
    assert_eq!(
        explicit.resolve_effective_mode(true).unwrap(),
        EffectiveToolSearchMode::Explicit
    );

    let auto = ToolSearchConfig {
        mode: ToolSearchMode::Auto,
        ..ToolSearchConfig::default()
    };
    assert_eq!(
        auto.resolve_effective_mode(true).unwrap(),
        EffectiveToolSearchMode::ProviderNative
    );
    assert_eq!(
        auto.resolve_effective_mode(false).unwrap(),
        EffectiveToolSearchMode::Explicit
    );

    let native = ToolSearchConfig::provider_native();
    assert_eq!(
        native.resolve_effective_mode(true).unwrap(),
        EffectiveToolSearchMode::ProviderNative
    );
    assert_eq!(
        native.resolve_effective_mode(false).unwrap(),
        EffectiveToolSearchMode::Explicit
    );

    let strict = ToolSearchConfig {
        fallback_to_explicit_tools: false,
        ..ToolSearchConfig::provider_native()
    };
    let error = strict.resolve_effective_mode(false).unwrap_err();
    assert_eq!(error, ToolSearchModeError::ProviderNativeUnsupported);
    assert!(error.to_string().contains("fallback_to_explicit_tools"));
}

struct BareEngine {
    forwards_images_for: Option<&'static str>,
}

#[async_trait::async_trait]
impl InferenceEngine for BareEngine {
    fn id(&self) -> InferenceEngineId {
        "bare".to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        self.forwards_images_for == Some(model)
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        anyhow::bail!("not used")
    }
}

/// An engine that does not opt in is text only for tool results, even when
/// it accepts images from the user.
struct DefaultEngine;

#[async_trait::async_trait]
impl InferenceEngine for DefaultEngine {
    fn id(&self) -> InferenceEngineId {
        "default".to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            image_input: true,
            ..InferenceCapabilities::coding_agent_default()
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        anyhow::bail!("not used")
    }
}

#[test]
fn tool_result_images_are_off_unless_the_engine_opts_in_per_model() {
    let default = DefaultEngine;
    assert!(default.capabilities().image_input);
    assert!(!default.tool_result_image_input("any-model"));

    let engine: std::sync::Arc<dyn InferenceEngine> = std::sync::Arc::new(BareEngine {
        forwards_images_for: Some("vision-model"),
    });
    assert!(engine.tool_result_image_input("vision-model"));
    assert!(!engine.tool_result_image_input("text-model"));
}

#[test]
fn model_selection_and_backend_model_roundtrip_model_ref() {
    let selection = ModelSelection::roder("openai", "gpt-6.1-sol");
    assert_eq!(selection.backend, crate::model_ref::BACKEND_RODER);
    assert_eq!(selection.to_string(), "roder/openai/gpt-6.1-sol");
    assert_eq!(
        selection.model_ref(),
        crate::model_ref::ModelRef::roder("openai", "gpt-6.1-sol")
    );

    // Deserializing without backend defaults to "roder".
    let decoded: ModelSelection = serde_json::from_value(serde_json::json!({
        "provider": "anthropic",
        "model": "claude-sonnet-5"
    }))
    .unwrap();
    assert_eq!(decoded.backend, crate::model_ref::BACKEND_RODER);
    assert_eq!(decoded.to_string(), "roder/anthropic/claude-sonnet-5");

    let pi_ref = crate::model_ref::ModelRef::parse("pi/anthropic/claude-sonnet-4-5").unwrap();
    let pi_sel = ModelSelection::from_ref(pi_ref.clone());
    assert_eq!(pi_sel.model_ref(), pi_ref);
    assert_eq!(pi_sel.to_string(), "pi/anthropic/claude-sonnet-4-5");

    let backend_model = crate::backend::BackendModel {
        provider: "anthropic".to_string(),
        id: "claude-sonnet-4-5".to_string(),
        name: "Claude Sonnet 4.5".to_string(),
        context_window: Some(200_000),
        is_default: true,
        default_reasoning: "medium".to_string(),
        reasoning_efforts: vec!["medium".to_string()],
    };
    assert_eq!(backend_model.model_ref("pi"), pi_ref);
}

#[test]
fn runtime_hints_workspace_omits_none_and_roundtrips_some() {
    let default_json = serde_json::to_value(RuntimeHints::default()).unwrap();
    assert!(default_json.get("workspace").is_none());

    let hints = RuntimeHints {
        workspace: Some(std::path::PathBuf::from("/tmp/repo")),
        ..RuntimeHints::default()
    };
    let encoded = serde_json::to_value(&hints).unwrap();
    assert_eq!(encoded["workspace"], "/tmp/repo");
    let decoded: RuntimeHints = serde_json::from_value(encoded).unwrap();
    assert_eq!(
        decoded.workspace,
        Some(std::path::PathBuf::from("/tmp/repo"))
    );
}
