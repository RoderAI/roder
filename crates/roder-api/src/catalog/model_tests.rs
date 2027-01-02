use super::*;
use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};
use crate::model_ref::{BACKEND_CODEX, BACKEND_RODER, ModelRef};

#[test]
fn catalog_contains_roder_providers() {
    let ids = BUILT_IN_PROVIDERS
        .iter()
        .map(|provider| provider.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "mock",
            "openai",
            "codex",
            "anthropic",
            "claude-code",
            "gemini",
            "vertex",
            "bedrock",
            "xai",
            "supergrok",
            "opencode",
            "opencode-go",
            "openrouter",
            "fireworks",
            "roder-cloud",
            "cursor",
            "xiaomi-mimo",
            "xiaomi-mimo-token-plan",
            "synthetic",
            "deepseek",
            "hopper",
            "kimi-code"
        ]
    );
}

#[test]
fn vertex_provider_mirrors_gemini_models_under_vertex_id() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_VERTEX)
        .unwrap();

    assert_eq!(provider.default_model, "gemini-helium");
    assert_eq!(provider.env_key, Some("GOOGLE_APPLICATION_CREDENTIALS"));
    assert_eq!(provider.env_aliases, &["VERTEX_CREDENTIALS_JSON"]);

    let model = lookup_provider_model(PROVIDER_VERTEX, "gemini-helium").unwrap();
    assert_eq!(model.provider, PROVIDER_VERTEX);
    assert_eq!(model.context_window, 1_048_576);
    assert!(model.supports_tools);
    assert_eq!(
        model.schema_policy,
        ModelSchemaPolicy::StandardRequiredFirst
    );
    assert_eq!(
        model.instruction_overlay,
        ModelInstructionOverlay::IntuitiveContext
    );
    assert!(!model.parallel_tool_calls);
}

#[test]
fn codex_model_list_matches_current_subscription_roster() {
    let codex_provider = built_in_providers()
        .iter()
        .find(|provider| provider.id == PROVIDER_CODEX)
        .expect("codex provider");
    assert_eq!(codex_provider.default_model, "gpt-6.1-sol");

    let ids = models_for_codex(false)
        .into_iter()
        .map(|model| model.id)
        .collect::<Vec<_>>();

    assert_eq!(
        ids,
        vec![
            "gpt-6.3-astra",
            "gpt-6.2-sol",
            "gpt-6.1-terra",
            "gpt-6.1-sol",
            "gpt-6-luna",
        ]
    );
}

#[test]
fn older_astra_versions_are_not_in_the_built_in_catalog() {
    for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
        for id in ["gpt-6-astra", "gpt-6.2-astra"] {
            assert!(lookup_provider_model(provider, id).is_none());
            assert!(is_retired_astra_model(provider, id));
        }
        assert!(!is_retired_astra_model(provider, "gpt-6.3-astra"));
    }
    for id in ["openai/gpt-6-astra", "openai/gpt-6.2-astra"] {
        assert!(lookup_provider_model(PROVIDER_OPENROUTER, id).is_none());
    }
    assert!(is_retired_astra_model(
        PROVIDER_OPENROUTER,
        "openai/gpt-6.2-astra-pro:batch"
    ));
    assert!(!is_retired_astra_model(
        PROVIDER_OPENROUTER,
        "openai/gpt-6.3-astra:batch"
    ));
    assert!(!is_retired_astra_model("azure", "gpt-6.2-astra"));
}

#[test]
fn new_codex_models_match_current_subscription_metadata() {
    let assert_model = |id: &str,
                        name: &str,
                        description: &str,
                        default_reasoning: &str,
                        efforts: &[&str],
                        context_window: u32,
                        max_context_window: u32| {
        let model = lookup_provider_model(PROVIDER_OPENAI, id).unwrap();

        assert_eq!(model.display_name, name, "{id} display name");
        assert_eq!(model.description, description, "{id} description");
        assert_eq!(model.provider, PROVIDER_OPENAI, "{id} provider");
        assert_eq!(
            model.default_reasoning, default_reasoning,
            "{id} default reasoning"
        );
        assert_eq!(
            model
                .supported_reasoning
                .iter()
                .map(|option| option.effort)
                .collect::<Vec<_>>(),
            efforts,
            "{id} efforts"
        );
        assert_eq!(model.context_window, context_window, "{id} context window");
        assert_eq!(
            model.max_context_window, max_context_window,
            "{id} max context window"
        );
        assert_eq!(
            model.auto_compact_token_limit,
            context_window.saturating_mul(9) / 10,
            "{id} auto compact limit"
        );
        assert!(model.supports_compaction, "{id} compaction support");
        assert!(model.supports_images, "{id} image support");
        assert!(model.supports_tools, "{id} tool support");
        let offered = matches!(id, "gpt-6-luna" | "gpt-6.1-sol" | "gpt-6.1-terra");
        assert_eq!(model.hidden, !offered, "{id} visibility");
    };

    assert_model(
        "gpt-6-sol",
        "GPT-6 Sol",
        "Agentic coding model balancing intelligence and cost.",
        REASONING_MEDIUM,
        &[
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-6.1-terra",
        "GPT-6.1 Terra",
        "Fast computer-use and coding model with a 500k default context window. $1 / $5 per 1M input/output tokens.",
        REASONING_MEDIUM,
        &[
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-6.1-sol",
        "GPT-6.1-Sol",
        "Agentic coding model balancing intelligence and cost.",
        REASONING_MEDIUM,
        &[
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-6-luna",
        "GPT-6 Luna",
        "Efficient model for focused, high-volume tasks.",
        REASONING_MEDIUM,
        &[
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-5.6-sol",
        "GPT-5.6-Sol",
        "Latest frontier agentic coding model.",
        REASONING_LOW,
        &[
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
            REASONING_ULTRA,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-5.6-terra",
        "GPT-5.6-Terra",
        "Balanced agentic coding model for everyday work.",
        REASONING_MEDIUM,
        &[
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
            REASONING_ULTRA,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-5.6-luna",
        "GPT-5.6-Luna",
        "Fast and affordable agentic coding model.",
        REASONING_MEDIUM,
        &[
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ],
        500_000,
        872_000,
    );
    assert_model(
        "gpt-5.4",
        "GPT-5.4",
        "Strong model for everyday coding.",
        REASONING_MEDIUM,
        &[
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
        ],
        500_000,
        1_000_000,
    );
}

#[test]
fn zeroentropy_embedding_model_is_hidden_from_chat_lists() {
    assert!(lookup_provider_model(PROVIDER_ZEROENTROPY, "zembed-1").is_some());
    assert!(
        models_for_provider(PROVIDER_ZEROENTROPY, false)
            .iter()
            .all(|model| model.id != "zembed-1")
    );
    let model = lookup_provider_model(PROVIDER_ZEROENTROPY, "zembed-1").unwrap();
    assert!(model.hidden);
    assert!(!model.supports_tools);
}

#[test]
fn xiaomi_mimo_catalog_uses_chat_completions_kind_and_exact_model_ids() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_XIAOMI_MIMO)
        .unwrap();
    let token_plan = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_XIAOMI_MIMO_TOKEN_PLAN)
        .unwrap();

    assert_eq!(provider.kind, PROVIDER_KIND_CHAT_COMPLETIONS);
    assert_eq!(token_plan.kind, PROVIDER_KIND_CHAT_COMPLETIONS);
    assert_eq!(provider.env_key, Some("MIMO_API_KEY"));
    assert_eq!(token_plan.env_key, Some("MIMO_TOKEN_PLAN_API_KEY"));

    let ids = models_for_provider(PROVIDER_XIAOMI_MIMO, false)
        .into_iter()
        .map(|model| model.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "mimo-v2.5-pro",
            "mimo-v2-pro",
            "mimo-v2.5",
            "mimo-v2-omni",
            "mimo-v2-flash"
        ]
    );
    assert!(lookup_provider_model(PROVIDER_XIAOMI_MIMO, "out-of-v2-flash").is_none());
}

#[test]
fn provider_aliases_normalize_xai_and_supergrok() {
    assert_eq!(normalize_provider_id("grok"), PROVIDER_XAI);
    assert_eq!(normalize_provider_id("x.ai"), PROVIDER_XAI);
    assert_eq!(normalize_provider_id("x-ai"), PROVIDER_XAI);
    assert_eq!(normalize_provider_id("xai-oauth"), PROVIDER_SUPERGROK);
    assert_eq!(normalize_provider_id("grok-oauth"), PROVIDER_SUPERGROK);
    assert_eq!(normalize_provider_id("supergrok"), PROVIDER_SUPERGROK);
    assert_eq!(normalize_provider_id("grok-build"), PROVIDER_SUPERGROK);
    assert_eq!(normalize_provider_id("composer"), PROVIDER_CURSOR);
}

#[test]
fn cursor_catalog_profile_is_text_only_agentservice() {
    let model_ref = ModelRef::roder(PROVIDER_CURSOR, "composer-2.5");
    let composer = lookup_model_ref(&model_ref).unwrap();
    assert_eq!(composer.provider, PROVIDER_CURSOR);
    assert!(!composer.supports_tools);
    assert!(!composer.supports_structured);

    let profile = built_in_model_profile(&model_ref).unwrap();
    assert_eq!(profile.backend, BACKEND_RODER);
    assert_eq!(profile.provider, PROVIDER_CURSOR);
    assert_eq!(profile.model_ref(), model_ref);
    assert_eq!(
        profile.schema_policy,
        ModelSchemaPolicy::StandardRequiredFirst
    );
    assert_eq!(
        profile.instruction_overlay,
        ModelInstructionOverlay::Standard
    );
    assert_eq!(profile.parallel_tool_calls, Some(false));
}

#[test]
fn strict_model_ref_lookup_separates_providers_and_rejects_fallbacks() {
    let cursor_ref = ModelRef::roder(PROVIDER_CURSOR, "claude-opus-4-8");
    let cursor = built_in_model_profile(&cursor_ref).unwrap();
    assert_eq!(cursor.provider, PROVIDER_CURSOR);
    assert_eq!(cursor.model_ref(), cursor_ref);
    assert_eq!(
        cursor.instruction_overlay,
        ModelInstructionOverlay::Standard
    );
    assert_eq!(cursor.parallel_tool_calls, Some(false));

    let anthropic_ref = ModelRef::roder(PROVIDER_ANTHROPIC, "claude-opus-4-8");
    let anthropic = built_in_model_profile(&anthropic_ref).unwrap();
    assert_eq!(anthropic.provider, PROVIDER_ANTHROPIC);
    assert_eq!(anthropic.model_ref(), anthropic_ref);
    assert_eq!(
        anthropic.instruction_overlay,
        ModelInstructionOverlay::IntuitiveContext
    );

    // Unknown or mismatched provider MUST NOT fall back to id-only resolution.
    assert!(
        built_in_model_profile(&ModelRef::roder("does-not-exist", "claude-opus-4-8")).is_none()
    );
    assert!(lookup_provider_model("does-not-exist", "claude-opus-4-8").is_none());
    assert!(lookup_provider_model(PROVIDER_OPENAI, "claude-opus-4-8").is_none());

    // External backends MUST NOT resolve against native roder catalog entries.
    let external_ref = ModelRef::new(BACKEND_CODEX, PROVIDER_OPENAI, "gpt-6.2-sol").unwrap();
    assert!(lookup_model_ref(&external_ref).is_none());
    assert!(built_in_model_profile(&external_ref).is_none());
}

#[test]
fn cursor_opus_advertises_configurable_reasoning_effort() {
    let opus = models_for_provider(PROVIDER_CURSOR, false)
        .into_iter()
        .find(|model| model.id == "claude-opus-4-8")
        .expect("cursor catalog should expose claude-opus-4-8");

    assert_eq!(opus.default_reasoning.as_deref(), Some(REASONING_HIGH));
    assert_eq!(
        opus.supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX
        ]
    );

    let sonnet = models_for_provider(PROVIDER_CURSOR, false)
        .into_iter()
        .find(|model| model.id == "claude-sonnet-4-6")
        .expect("cursor catalog should expose claude-sonnet-4-6");
    assert_eq!(sonnet.default_reasoning.as_deref(), Some(REASONING_MEDIUM));
    assert_eq!(
        sonnet
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_MAX
        ]
    );
}

#[test]
fn auto_compact_defaults_to_ninety_percent_of_context_window() {
    for model in BUILT_IN_MODELS {
        if model.context_window == 0 || model.auto_compact_token_limit == 0 {
            continue;
        }
        assert_eq!(
            model.auto_compact_token_limit,
            model.context_window.saturating_mul(9) / 10,
            "{} should compact at 90% of its context window",
            model.id
        );
    }
}
