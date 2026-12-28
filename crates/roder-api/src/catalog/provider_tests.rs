use super::*;
use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};
use crate::model_ref::{BACKEND_RODER, ModelRef};

#[test]
fn openrouter_catalog_resolves_kimi_k3_with_live_limits() {
    let k3 = lookup_provider_model(PROVIDER_OPENROUTER, "moonshotai/kimi-k3")
        .expect("kimi k3 is catalogued");
    assert_eq!(k3.context_window, 1_048_576);
    assert!(k3.supports_images);
    assert!(!k3.supported_reasoning.is_empty());
    assert_eq!(k3.auto_compact_token_limit, 943_718);
}

#[test]
fn gemini_provider_defaults_to_helium() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_GEMINI)
        .unwrap();

    assert_eq!(provider.default_model, "gemini-helium");

    let model = lookup_provider_model(PROVIDER_GEMINI, "gemini-helium").unwrap();
    assert_eq!(model.display_name, "Gemini Helium");
    assert_eq!(model.provider, PROVIDER_GEMINI);
    assert_eq!(model.context_window, 1_048_576);
    assert_eq!(model.default_reasoning, REASONING_HIGH);
    assert!(model.supports_tools);
    assert!(model.supports_structured);
    assert_eq!(
        model
            .supported_reasoning
            .iter()
            .map(|option| option.effort)
            .collect::<Vec<_>>(),
        vec![
            REASONING_MINIMAL,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
        ]
    );
}

#[test]
fn catalog_contains_roder_visible_models() {
    let ids = built_in_models(false)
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
            "claude-fable-5-2",
            "claude-opus-5-6",
            "claude-opus-5-5",
            "claude-sonnet-5",
            "claude-sonnet-5-6",
            "claude-sonnet-5-5",
            "claude-fable-5-1",
            "claude-fable-5",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-sonnet-4-6",
            "claude-haiku-4-5-20251001",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "claude-opus-5-6",
            "claude-opus-5-5",
            "claude-sonnet-5",
            "claude-sonnet-5-6",
            "claude-sonnet-5-5",
            "fable",
            "sonnet",
            "opus",
            "haiku",
            "claude-haiku-5-5",
            "claude-sonnet-4-6",
            "claude-opus-4-8",
            "claude-fable-5",
            "claude-fable-5-1",
            "gemini-helium",
            "gemini-4-neon",
            "gemini-4-carbon",
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.1-pro-preview",
            "gemini-3.1-pro-preview-customtools",
            "gemini-helium",
            "gemini-4-neon",
            "gemini-4-carbon",
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.1-pro-preview",
            "gemini-3.1-pro-preview-customtools",
            "grok-4.7",
            "grok-4.6",
            "grok-4.3",
            "grok-4.20-multi-agent-0309",
            "grok-4.20-0309-reasoning",
            "grok-4.20-0309-non-reasoning",
            "grok-4.7",
            "grok-4.6",
            "grok-composer-2.5-fast",
            "gpt-6.1-sol",
            "big-pickle",
            "mimo-v2.5-free",
            "nemotron-3-ultra-free",
            "north-mini-code-free",
            "deepseek-v4-flash",
            "deepseek-v4-pro",
            "kimi-k2.6",
            "qwen3.6-plus",
            "glm-5.1",
            "deepseek-v4-flash",
            "deepseek-v4-pro",
            "kimi-for-coding",
            "x-ai/grok-4.6",
            "x-ai/grok-4.7",
            "moonshotai/kimi-k3",
            "moonshotai/kimi-k2.7-code",
            "moonshotai/kimi-k2.6",
            "anthropic/claude-fable-5.2",
            "anthropic/claude-opus-5.6",
            "anthropic/claude-sonnet-5.6",
            "anthropic/claude-opus-5.5",
            "anthropic/claude-sonnet-5.5",
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-fable-5.1",
            "anthropic/claude-opus-5",
            "openai/gpt-6.1-terra",
            "openai/gpt-6.1-sol",
            "openai/gpt-6-luna",
            "openai/gpt-6.3-astra",
            "google/gemini-3.8-flash",
            "google/gemini-3.7-flash",
            "deepseek/deepseek-v4-pro-0813",
            "deepseek/deepseek-v4.1-flash",
            "deepseek/deepseek-v4.1-flash-1017",
            "qwen/qwen3.8-max-0902",
            "qwen/qwen3.8-flash",
            "z-ai/glm-5.3",
            "z-ai/glm-5.3-flash",
            "xiaomi/mimo-v2.6-pro",
            "mistralai/mistral-large-4-0",
            "meta/muse-spark-1.3",
            "accounts/fireworks/models/qwen3-235b-a22b",
            "roder.cloud/free",
            "roder.cloud/anthropic/claude-opus-4-7",
            "roder.cloud/google/gemini-3.1-pro-preview",
            "mimo-v2.5-pro",
            "mimo-v2-pro",
            "mimo-v2.5",
            "mimo-v2-omni",
            "mimo-v2-flash",
            "mimo-v2.5-pro",
            "mimo-v2-pro",
            "mimo-v2.5",
            "mimo-v2-omni",
            "mimo-v2-flash",
            "syn:large:text",
            "syn:small:text",
            "syn:large:vision",
            "syn:small:vision",
            "hf:MiniMaxAI/MiniMax-M3",
            "hf:Qwen/Qwen3.6-27B",
            "hf:moonshotai/Kimi-K2.6",
            "hf:nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-NVFP4",
            "hf:zai-org/GLM-4.7",
            "hf:zai-org/GLM-4.7-Flash",
            "hf:zai-org/GLM-5.1",
            "hf:zai-org/GLM-5.2",
            "hf:openai/gpt-oss-120b",
            "hf:Qwen/Qwen3.5-397B-A17B",
            "deepseek-flash",
            "deepseek-v4-pro",
            "deepseek-v4.1-flash-1017",
            "deepseek-v4.1-flash-1017-abliterated",
            "composer-2.5",
            "composer-2.5-fast",
            "claude-fable-5",
            "claude-opus-4-8",
            "claude-sonnet-4-6",
            "gemini-3.1-pro",
            "gemini-4-argon",
            "grok-4.6",
            "gemini-3.7-flash",
            "global.anthropic.claude-sonnet-4-5-20250929-v1:0",
            "global.anthropic.claude-haiku-4-5-20251001-v1:0",
            "global.anthropic.claude-opus-4-6-v1",
            "global.anthropic.claude-sonnet-4-6",
            "us.amazon.nova-pro-v1:0",
            "global.amazon.nova-2-lite-v1:0",
        ]
    );
}

#[test]
fn synthetic_model_ids_preserve_alias_and_hf_segments() {
    assert_eq!(normalize_provider_id("synthetic"), PROVIDER_SYNTHETIC);
    assert_eq!(normalize_provider_id("synthetic.new"), PROVIDER_SYNTHETIC);
    let alias =
        lookup_provider_model(PROVIDER_SYNTHETIC, "syn:large:text").expect("syn alias resolves");
    assert_eq!(alias.id, "syn:large:text");
    assert_eq!(alias.provider, PROVIDER_SYNTHETIC);
    let parsed = ModelRef::parse("roder/synthetic/hf:zai-org/GLM-5.2").unwrap();
    assert_eq!(parsed.backend, BACKEND_RODER);
    assert_eq!(parsed.provider, PROVIDER_SYNTHETIC);
    assert_eq!(parsed.model_id, "hf:zai-org/GLM-5.2");
}

#[test]
fn synthetic_always_on_models_are_pinned_with_documented_context_windows() {
    let glm_5_2 =
        lookup_provider_model(PROVIDER_SYNTHETIC, "hf:zai-org/GLM-5.2").expect("GLM-5.2 pinned");
    assert_eq!(glm_5_2.provider, PROVIDER_SYNTHETIC);
    assert_eq!(glm_5_2.context_window, 524_288);
    assert!(!glm_5_2.supports_images);

    let minimax = lookup_provider_model(PROVIDER_SYNTHETIC, "hf:MiniMaxAI/MiniMax-M3")
        .expect("MiniMax-M3 pinned");
    assert_eq!(minimax.context_window, 524_288);

    let glm_4_7 =
        lookup_provider_model(PROVIDER_SYNTHETIC, "hf:zai-org/GLM-4.7").expect("GLM-4.7 pinned");
    assert_eq!(glm_4_7.context_window, 202_752);

    let gpt_oss = lookup_provider_model(PROVIDER_SYNTHETIC, "hf:openai/gpt-oss-120b")
        .expect("gpt-oss-120b pinned");
    assert_eq!(gpt_oss.context_window, 131_072);

    let qwen_3_5 = lookup_provider_model(PROVIDER_SYNTHETIC, "hf:Qwen/Qwen3.5-397B-A17B")
        .expect("Qwen3.5 397B pinned");
    assert_eq!(qwen_3_5.context_window, 262_144);

    let always_on = [
        "hf:MiniMaxAI/MiniMax-M3",
        "hf:Qwen/Qwen3.6-27B",
        "hf:moonshotai/Kimi-K2.6",
        "hf:nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-NVFP4",
        "hf:zai-org/GLM-4.7",
        "hf:zai-org/GLM-4.7-Flash",
        "hf:zai-org/GLM-5.1",
        "hf:zai-org/GLM-5.2",
        "hf:openai/gpt-oss-120b",
        "hf:Qwen/Qwen3.5-397B-A17B",
    ];
    for id in always_on {
        let entry = lookup_provider_model(PROVIDER_SYNTHETIC, id)
            .unwrap_or_else(|| panic!("{id} should be pinned in the synthetic catalog"));
        assert_eq!(entry.provider, PROVIDER_SYNTHETIC);
        assert!(entry.supports_tools);
        assert!(entry.supports_structured);
    }
}

#[test]
fn claude_haiku_does_not_advertise_server_side_compaction() {
    let haiku = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-haiku-4-5-20251001").unwrap();
    assert!(!haiku.supports_compaction);
    assert_eq!(haiku.auto_compact_token_limit, 180_000);
}

#[test]
fn google_embedding_model_is_hidden_from_chat_lists() {
    assert!(lookup_provider_model(PROVIDER_GOOGLE, "gemini-embedding-2").is_some());
    assert!(
        models_for_provider(PROVIDER_GOOGLE, false)
            .iter()
            .all(|model| model.id != "gemini-embedding-2")
    );
    let model = lookup_provider_model(PROVIDER_GOOGLE, "gemini-embedding-2").unwrap();
    assert!(model.hidden);
    assert!(!model.supports_tools);
}

#[test]
fn catalog_model_profile_derives_openai_defaults() {
    let model_ref = ModelRef::roder(PROVIDER_OPENAI, "gpt-5.5");
    let profile = built_in_model_profile(&model_ref).unwrap();

    assert_eq!(profile.backend, BACKEND_RODER);
    assert_eq!(profile.provider, PROVIDER_OPENAI);
    assert_eq!(profile.model_ref(), model_ref);
    assert_eq!(profile.edit_tool.as_deref(), Some(EDIT_TOOL_PATCH));
    assert_eq!(profile.schema_policy, ModelSchemaPolicy::RequiredFirstFlat);
    assert_eq!(
        profile.instruction_overlay,
        ModelInstructionOverlay::LiteralToolOutputs
    );
    assert_eq!(profile.reasoning.execution.as_deref(), Some(REASONING_LOW));
    assert_eq!(profile.parallel_tool_calls, Some(true));
}

#[test]
fn supergrok_catalog_exposes_grok_47_46_and_composer_with_expected_context_windows() {
    let grok47 = lookup_provider_model(PROVIDER_SUPERGROK, "grok-4.7").unwrap();
    assert_eq!(grok47.display_name, "Grok 4.7");
    assert_eq!(grok47.context_window, 500_000);
    assert_eq!(grok47.auto_compact_token_limit, 450_000);
    assert_eq!(grok47.default_reasoning, REASONING_HIGH);

    let grok46 = lookup_provider_model(PROVIDER_SUPERGROK, "grok-4.6").unwrap();
    assert_eq!(grok46.display_name, "Grok 4.6");
    assert_eq!(grok46.context_window, 500_000);
    assert_eq!(grok46.auto_compact_token_limit, 450_000);
    assert_eq!(grok46.default_reasoning, REASONING_HIGH);

    let composer = lookup_provider_model(PROVIDER_SUPERGROK, "grok-composer-2.5-fast").unwrap();
    assert_eq!(composer.display_name, "Grok Composer 2.5 Fast");
    assert_eq!(composer.context_window, 200_000);
    assert_eq!(composer.auto_compact_token_limit, 180_000);
    assert!(composer.supported_reasoning.is_empty());
    assert!(!composer.supports_images);

    let visible = models_for_provider(PROVIDER_SUPERGROK, false)
        .into_iter()
        .map(|model| model.id)
        .collect::<Vec<_>>();
    assert_eq!(
        visible,
        vec![
            "grok-4.7".to_string(),
            "grok-4.6".to_string(),
            "grok-composer-2.5-fast".to_string(),
        ]
    );
}

#[test]
fn fireworks_catalog_preserves_account_scoped_default_model() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_FIREWORKS)
        .unwrap();

    assert_eq!(
        provider.default_model,
        "accounts/fireworks/models/qwen3-235b-a22b"
    );
    assert_eq!(provider.env_key, Some("FIREWORKS_API_KEY"));
    assert_eq!(provider.env_aliases, &["RODER_FIREWORKS_API_KEY"]);

    let model = lookup_provider_model(PROVIDER_FIREWORKS, provider.default_model).unwrap();
    assert_eq!(model.provider, PROVIDER_FIREWORKS);
    assert!(model.supports_tools);
    assert!(model.supports_structured);
    assert_eq!(model.schema_policy, ModelSchemaPolicy::RequiredFirstFlat);
    assert_eq!(
        model.instruction_overlay,
        ModelInstructionOverlay::LiteralToolOutputs
    );
    assert!(model.parallel_tool_calls);
}

#[test]
fn retired_gpt_5_models_are_hidden_but_still_resolvable() {
    let visible = built_in_models(false)
        .into_iter()
        .map(|model| model.id)
        .collect::<Vec<_>>();
    for (provider, id) in [
        (PROVIDER_OPENAI, "gpt-5.6-sol"),
        (PROVIDER_OPENAI, "gpt-5.6-terra"),
        (PROVIDER_OPENAI, "gpt-5.6-luna"),
        (PROVIDER_OPENAI, "gpt-5.5"),
        (PROVIDER_CURSOR, "gpt-5.5-fast"),
        (PROVIDER_OPENAI, "gpt-5.4"),
        (PROVIDER_OPENAI, "gpt-5.4-mini"),
        (PROVIDER_CODEX, "gpt-5.3-codex-spark"),
        (PROVIDER_RODER_CLOUD, "roder.cloud/openai/gpt-5.5"),
    ] {
        assert!(
            !visible.contains(&id),
            "{id} should be hidden from model lists"
        );
        assert!(
            lookup_provider_model(provider, id).is_some(),
            "{provider}/{id} should still resolve"
        );
    }
    assert!(
        !visible.contains(&"gpt-6-sol")
            && visible.contains(&"gpt-6.1-sol")
            && visible.contains(&"gpt-6.1-terra")
    );
    assert!(lookup_provider_model(PROVIDER_OPENAI, "gpt-6-sol").is_some());
}

#[test]
fn claude_opus_and_sonnet_advertise_max_effort() {
    let efforts = |provider: &str, id: &str| {
        lookup_provider_model(provider, id)
            .unwrap()
            .supported_reasoning
            .iter()
            .map(|option| option.effort)
            .collect::<Vec<_>>()
    };

    for id in ["claude-opus-4-8", "claude-opus-4-7"] {
        assert_eq!(
            efforts(PROVIDER_ANTHROPIC, id),
            vec![
                REASONING_LOW,
                REASONING_MEDIUM,
                REASONING_HIGH,
                REASONING_XHIGH,
                REASONING_MAX
            ],
            "{id} effort levels"
        );
    }

    assert_eq!(
        efforts(PROVIDER_ANTHROPIC, "claude-sonnet-4-6"),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_MAX
        ]
    );

    assert!(!efforts(PROVIDER_OPENAI, "gpt-5.5").contains(&REASONING_MAX));
}
