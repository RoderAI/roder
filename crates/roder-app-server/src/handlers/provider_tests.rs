use super::*;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::inference::{
    ModelHarnessProfile, ModelInstructionOverlay, ModelProfileReasoning, ModelSchemaPolicy,
};

#[test]
fn model_switch_provider_status_fields_serialize_with_active_profile() {
    let model_ref = ModelRef::roder(PROVIDER_MOCK, "gpt-5.5");
    let cfg = roder_core::RuntimeConfig {
        default_provider: PROVIDER_MOCK.to_string(),
        default_model: "gpt-5.5".to_string(),
        model_profiles: std::collections::HashMap::from([(
            model_ref,
            ModelHarnessProfile {
                backend: BACKEND_RODER.to_string(),
                model: "gpt-5.5".to_string(),
                provider: PROVIDER_MOCK.to_string(),
                edit_tool: Some("patch".to_string()),
                schema_policy: ModelSchemaPolicy::RequiredFirstFlat,
                instruction_overlay: ModelInstructionOverlay::LiteralToolOutputs,
                reasoning: ModelProfileReasoning::default(),
                parallel_tool_calls: Some(true),
                auto_compact_token_limit: Some(180_000),
            },
        )]),
        ..roder_core::RuntimeConfig::default()
    };
    let result = ProviderSelectResult {
        backend: BACKEND_RODER.to_string(),
        provider: cfg.default_provider.clone(),
        model: cfg.default_model.clone(),
        reasoning: "medium".to_string(),
        model_profile: Some(active_model_profile_label(&cfg)),
        model_switch_summary: Some(
            "Model switch summary: previous profile roder/mock/mock. Current profile roder/mock/gpt-5.5."
                .to_string(),
        ),
    };

    let value = serde_json::to_value(result).unwrap();
    assert_eq!(value["backend"], "roder");
    assert_eq!(value["modelProfile"], "gpt-5.5");
    assert!(
        value["modelSwitchSummary"]
            .as_str()
            .unwrap()
            .contains("previous profile roder/mock/mock")
    );
}

#[test]
fn native_backend_provider_model_resolution_validates_backend_and_model_ref() {
    assert_eq!(
        resolve_native_backend_provider_model(
            Some("roder".into()),
            "openai".into(),
            Some("gpt-5.4".into()),
        )
        .unwrap(),
        ("openai".into(), Some("gpt-5.4".into()))
    );
    assert_eq!(
        resolve_native_backend_provider_model(
            None,
            "openrouter".into(),
            Some("roder/openrouter/x-ai/grok-4.6".into()),
        )
        .unwrap(),
        ("openrouter".into(), Some("x-ai/grok-4.6".into()))
    );
    assert_eq!(
        resolve_native_backend_provider_model(None, "roder/anthropic/claude-sonnet-5".into(), None)
            .unwrap(),
        ("anthropic".into(), Some("claude-sonnet-5".into()))
    );
    assert!(
        resolve_native_backend_provider_model(
            Some("codex".into()),
            "openai".into(),
            Some("gpt-6.2-sol".into()),
        )
        .is_err()
    );
    assert!(
        resolve_native_backend_provider_model(
            None,
            "openai".into(),
            Some("codex/openai/gpt-6.2-sol".into()),
        )
        .is_err()
    );
    assert!(
        resolve_native_backend_provider_model(
            None,
            "anthropic".into(),
            Some("roder/openai/gpt-5.4".into()),
        )
        .is_err()
    );
}
