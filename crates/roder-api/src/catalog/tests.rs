use super::*;
use crate::inference::{ModelDescriptor, ModelInstructionOverlay, ModelSchemaPolicy};
use crate::model_ref::ModelRef;

#[test]
fn openrouter_catalog_entries_are_well_formed() {
    let entries = BUILT_IN_MODELS
        .iter()
        .filter(|model| model.provider == PROVIDER_OPENROUTER)
        .collect::<Vec<_>>();
    assert!(!entries.is_empty());
    for model in entries {
        assert!(
            model.id.contains('/'),
            "{} is not an OpenRouter slug",
            model.id
        );
        assert!(
            model.context_window > 0,
            "{} has no context window",
            model.id
        );
        assert_eq!(
            model.max_context_window, model.context_window,
            "{}",
            model.id
        );
        assert!(
            model.auto_compact_token_limit > 0
                && model.auto_compact_token_limit < model.context_window,
            "{} compaction threshold must sit inside its window",
            model.id
        );
        // OpenRouter accepts `context_management` but never compacts, so
        // roder has to do it client-side at the threshold.
        assert!(
            !model.supports_compaction,
            "{} must compact client-side",
            model.id
        );
        assert!(model.supports_tools, "{} must support tools", model.id);
    }
}

#[test]
fn gemini_38_flash_is_offered_on_both_google_providers() {
    for provider in [PROVIDER_GEMINI, PROVIDER_VERTEX] {
        let model = lookup_provider_model(provider, "gemini-3.8-flash").unwrap();
        assert_eq!(model.provider, provider);
        assert_eq!(model.display_name, "Gemini 3.8 Flash");
        assert_eq!(model.context_window, 1_048_576);
        assert_eq!(model.auto_compact_token_limit, 943_718);
        assert_eq!(model.default_reasoning, REASONING_MEDIUM);
        assert!(model.supports_tools);
        assert!(model.supports_structured);
        assert!(model.supports_images);
        assert!(!model.hidden);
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
}

#[test]
fn provider_model_lists_match_roder_catalog() {
    assert_eq!(models_for_provider(PROVIDER_OPENAI, false).len(), 5);
    assert_eq!(models_for_codex(false).len(), 5);
    assert_eq!(models_for_provider(PROVIDER_ANTHROPIC, false).len(), 13);
    assert_eq!(models_for_provider(PROVIDER_CLAUDE_CODE, false).len(), 15);
    assert_eq!(models_for_provider(PROVIDER_GEMINI, false).len(), 7);
    assert_eq!(models_for_provider(PROVIDER_VERTEX, false).len(), 6);
    assert_eq!(models_for_provider(PROVIDER_BEDROCK, false).len(), 6);
    assert_eq!(models_for_provider(PROVIDER_XAI, false).len(), 6);
    assert_eq!(models_for_provider(PROVIDER_SUPERGROK, false).len(), 3);
    assert_eq!(models_for_provider(PROVIDER_OPENCODE, false).len(), 7);
    assert_eq!(models_for_provider(PROVIDER_OPENCODE_GO, false).len(), 5);
    assert_eq!(models_for_provider(PROVIDER_OPENROUTER, false).len(), 29);
    assert_eq!(models_for_provider(PROVIDER_FIREWORKS, false).len(), 1);
    assert_eq!(models_for_provider(PROVIDER_RODER_CLOUD, false).len(), 3);
    assert_eq!(models_for_provider(PROVIDER_CURSOR, false).len(), 9);
    assert_eq!(models_for_provider(PROVIDER_XIAOMI_MIMO, false).len(), 5);
    assert_eq!(
        models_for_provider(PROVIDER_XIAOMI_MIMO_TOKEN_PLAN, false).len(),
        5
    );
    assert_eq!(models_for_provider(PROVIDER_KIMI_CODE, false).len(), 1);
    assert_eq!(models_for_provider(PROVIDER_SYNTHETIC, false).len(), 14);
    assert_eq!(models_for_provider(PROVIDER_DEEPSEEK, false).len(), 4);
    assert_eq!(models_for_provider(PROVIDER_HOPPER, false).len(), 2);
    assert_eq!(models_for_provider(PROVIDER_MOCK, true).len(), 1);
}

#[test]
fn hopper_catalog_defaults_to_newest_deepseek_flash() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_HOPPER)
        .expect("hopper provider registered");
    assert_eq!(provider.name, "Hopper");
    assert_eq!(provider.default_model, "deepseek-v4.1-flash-1017");
    assert_eq!(provider.base_url, Some("https://api.withhopper.com/v1"));
    assert_eq!(provider.env_key, Some("HOPPER_API_KEY"));
    assert_eq!(normalize_provider_id("withhopper"), PROVIDER_HOPPER);

    let models = models_for_provider(PROVIDER_HOPPER, false);
    let ids = models
        .iter()
        .map(|model| model.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "deepseek-v4.1-flash-1017",
            "deepseek-v4.1-flash-1017-abliterated"
        ]
    );
    let flash_ref = ModelRef::roder(PROVIDER_HOPPER, "deepseek-v4.1-flash-1017");
    let flash = lookup_model_ref(&flash_ref).expect("flash 1017");
    assert_eq!(flash.provider, PROVIDER_HOPPER);
    assert!(flash.supports_tools);
    assert_eq!(flash.schema_policy, ModelSchemaPolicy::RequiredFirstFlat);
    assert_eq!(
        flash.instruction_overlay,
        ModelInstructionOverlay::LiteralToolOutputs
    );
    assert!(flash.parallel_tool_calls);
    assert!(models.iter().all(|model| {
        lookup_provider_model(PROVIDER_HOPPER, &model.id)
            .is_some_and(|entry| entry.supports_images && !entry.supports_structured)
    }));
    assert!(!flash.supports_structured);
    assert_eq!(flash.context_window, 1_048_576);
    assert_eq!(flash.default_reasoning, REASONING_HIGH);
    assert!(model_supports_reasoning_effort(&flash_ref, REASONING_NONE));
    assert!(model_supports_reasoning_effort(&flash_ref, REASONING_MAX));
}

#[test]
fn deepseek_catalog_defaults_to_chat_model() {
    let provider = BUILT_IN_PROVIDERS
        .iter()
        .find(|provider| provider.id == PROVIDER_DEEPSEEK)
        .expect("deepseek provider registered");
    assert_eq!(provider.name, "DeepSeek Platform");
    assert_eq!(provider.default_model, "deepseek-chat");
    assert_eq!(provider.base_url, Some("https://api.deepseek.com/v1"));
    assert_eq!(provider.env_key, Some("DEEPSEEK_API_KEY"));
    assert_eq!(
        normalize_provider_id("deepseek-platform"),
        PROVIDER_DEEPSEEK
    );

    let chat_entry = lookup_provider_model(PROVIDER_DEEPSEEK, "deepseek-chat").unwrap();
    assert_eq!(
        chat_entry.schema_policy,
        ModelSchemaPolicy::RequiredFirstFlat
    );
    assert_eq!(
        chat_entry.instruction_overlay,
        ModelInstructionOverlay::LiteralToolOutputs
    );
    assert!(chat_entry.parallel_tool_calls);

    let models = models_for_provider(PROVIDER_DEEPSEEK, false);
    assert_eq!(models.len(), 4);
    assert!(models.iter().any(|model| model.id == "deepseek-chat"));
    assert!(models.iter().any(|model| model.id == "deepseek-reasoner"));
    assert!(models.iter().any(|model| model.id == "deepseek-v4-flash"));
    assert!(models.iter().any(|model| model.id == "deepseek-v4-pro"));

    let flash = models
        .iter()
        .find(|model| model.id == "deepseek-v4-flash")
        .expect("flash model");
    assert_eq!(flash.default_reasoning, Some(REASONING_HIGH.to_string()));
    assert_eq!(
        flash
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_NONE,
            REASONING_LOW,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX,
        ]
    );

    let chat = models
        .iter()
        .find(|model| model.id == "deepseek-chat")
        .expect("chat model");
    assert_eq!(chat.default_reasoning, Some(REASONING_NONE.to_string()));
    assert!(
        chat.supported_reasoning
            .iter()
            .any(|option| option.effort == REASONING_HIGH)
    );
}

#[test]
fn synthetic_catalog_defaults_to_large_text_alias() {
    let provider = built_in_providers()
        .iter()
        .find(|provider| provider.id == PROVIDER_SYNTHETIC)
        .expect("synthetic provider registered");
    assert_eq!(provider.name, "Synthetic");
    assert_eq!(provider.default_model, "syn:large:text");
    assert_eq!(
        provider.base_url,
        Some("https://api.synthetic.new/openai/v1")
    );
    assert_eq!(provider.env_key, Some("SYNTHETIC_API_KEY"));
    assert!(provider.env_aliases.contains(&"RODER_SYNTHETIC_API_KEY"));
    assert!(!provider.supports_websockets);

    let models = models_for_provider(PROVIDER_SYNTHETIC, false);
    let default = models
        .iter()
        .find(|model| model.id == provider.default_model)
        .expect("default synthetic model present");
    assert_eq!(default.name, "Synthetic Large (Text)");
    assert!(models.iter().any(|model| model.id == "syn:small:text"));
    let vision = lookup_provider_model(PROVIDER_SYNTHETIC, "syn:large:vision")
        .expect("vision alias present");
    assert!(vision.supports_images);
    assert_eq!(vision.schema_policy, ModelSchemaPolicy::RequiredFirstFlat);
    assert_eq!(
        vision.instruction_overlay,
        ModelInstructionOverlay::LiteralToolOutputs
    );
    assert!(vision.parallel_tool_calls);
}

#[test]
fn claude_routes_share_the_default_context_window() {
    let direct = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-sonnet-4-6").unwrap();
    let claude_code = lookup_provider_model(PROVIDER_CLAUDE_CODE, "claude-sonnet-4-6").unwrap();

    assert_eq!(direct.context_window, 500_000);
    assert_eq!(claude_code.context_window, 500_000);
    assert_eq!(claude_code.auto_compact_token_limit, 450_000);
    assert!(!claude_code.supports_compaction);
    assert!(direct.supports_compaction);
    assert_eq!(direct.auto_compact_token_limit, 450_000);
}

#[test]
fn claude_haiku_5_5_uses_the_large_claude_window() {
    for (provider, model) in [
        (PROVIDER_ANTHROPIC, "claude-haiku-5-5"),
        (PROVIDER_CLAUDE_CODE, "claude-haiku-5-5"),
        (PROVIDER_CLAUDE_CODE, "haiku"),
    ] {
        let entry = lookup_provider_model(provider, model).unwrap();
        assert_eq!(entry.context_window, 500_000, "{provider}/{model}");
        assert_eq!(
            entry.auto_compact_token_limit, 450_000,
            "{provider}/{model}"
        );
    }
    let haiku_45 = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-haiku-4-5-20251001").unwrap();
    assert_eq!(haiku_45.context_window, 200_000);
}

#[test]
fn claude_5_6_models_are_offered_on_every_claude_route() {
    for (provider, model) in [
        (PROVIDER_ANTHROPIC, "claude-opus-5-6"),
        (PROVIDER_ANTHROPIC, "claude-sonnet-5-6"),
        (PROVIDER_CLAUDE_CODE, "claude-opus-5-6"),
        (PROVIDER_CLAUDE_CODE, "claude-sonnet-5-6"),
        (PROVIDER_OPENROUTER, "anthropic/claude-opus-5.6"),
        (PROVIDER_OPENROUTER, "anthropic/claude-sonnet-5.6"),
    ] {
        let entry = lookup_provider_model(provider, model).unwrap();
        let window = if provider == PROVIDER_OPENROUTER {
            1_000_000
        } else {
            500_000
        };
        assert_eq!(entry.context_window, window, "{provider}/{model}");
        assert_eq!(
            entry.auto_compact_token_limit,
            window / 10 * 9,
            "{provider}/{model}"
        );
        assert_eq!(
            entry.default_reasoning, REASONING_MEDIUM,
            "{provider}/{model}"
        );
    }
}

#[test]
fn claude_fable_5_1_is_offered_directly_and_through_the_claude_code_harness() {
    let direct = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-fable-5-1").unwrap();
    assert_eq!(direct.display_name, "Claude Fable 5.1");
    assert_eq!(direct.context_window, 500_000);
    assert_eq!(direct.auto_compact_token_limit, 450_000);
    assert_eq!(direct.default_reasoning, REASONING_HIGH);
    assert!(direct.supports_compaction);
    assert_eq!(
        direct
            .supported_reasoning
            .iter()
            .map(|option| option.effort)
            .collect::<Vec<_>>(),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH,
            REASONING_MAX
        ]
    );

    let harness = lookup_provider_model(PROVIDER_CLAUDE_CODE, "claude-fable-5-1").unwrap();
    assert_eq!(harness.provider, PROVIDER_CLAUDE_CODE);
    assert_eq!(harness.context_window, 500_000);
    assert!(!harness.supports_compaction);

    let direct_52 = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-fable-5-2").unwrap();
    assert_eq!(direct_52.display_name, "Claude Fable 5.2");
    assert_eq!(direct_52.context_window, 500_000);
    assert!(direct_52.supports_compaction);
    assert!(
        direct_52
            .supported_reasoning
            .iter()
            .any(|opt| opt.effort == REASONING_XHIGH)
    );
    assert!(
        direct_52
            .supported_reasoning
            .iter()
            .any(|opt| opt.effort == REASONING_MAX)
    );

    let harness_52 = lookup_provider_model(PROVIDER_CLAUDE_CODE, "claude-fable-5-2").unwrap();
    assert_eq!(harness_52.context_window, 500_000);
    assert!(harness_52.supports_images);
    assert!(!harness_52.supports_compaction);
}

#[test]
fn xai_catalog_entries_match_current_grok_contract() {
    let grok46 = models_for_provider(PROVIDER_XAI, false)
        .into_iter()
        .find(|model| model.id == "grok-4.6")
        .unwrap();
    assert_eq!(grok46.context_window, Some(500_000));
    assert_eq!(grok46.default_reasoning.as_deref(), Some(REASONING_HIGH));
    assert_eq!(
        grok46
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH
        ]
    );

    let grok43 = models_for_provider(PROVIDER_XAI, false)
        .into_iter()
        .find(|model| model.id == "grok-4.3")
        .unwrap();
    assert_eq!(grok43.context_window, Some(1_000_000));
    assert_eq!(grok43.default_reasoning.as_deref(), Some(REASONING_LOW));
    assert_eq!(
        grok43
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_NONE,
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH
        ]
    );

    let grok420 = lookup_provider_model(PROVIDER_XAI, "grok-4.20-multi-agent-0309").unwrap();
    assert_eq!(grok420.context_window, 2_000_000);
    assert_eq!(grok420.auto_compact_token_limit, 1_800_000);
    assert_eq!(grok420.provider, PROVIDER_XAI);
    assert!(grok420.parallel_tool_calls);
}

#[test]
fn opencode_default_model_is_a_listed_opencode_model() {
    let provider = built_in_providers()
        .iter()
        .find(|provider| provider.id == PROVIDER_OPENCODE)
        .expect("opencode provider");
    assert!(
        models_for_provider(PROVIDER_OPENCODE, false)
            .iter()
            .any(|model| model.id == provider.default_model),
        "opencode default {} should be listed for opencode",
        provider.default_model
    );
}

#[test]
fn retired_cursor_gpt55_keeps_standard_reasoning_metadata() {
    let gpt55 = ModelDescriptor::from(
        lookup_provider_model(PROVIDER_CURSOR, "gpt-5.5")
            .expect("cursor catalog should still resolve retired gpt-5.5"),
    );

    assert_eq!(gpt55.default_reasoning.as_deref(), Some(REASONING_MEDIUM));
    assert_eq!(
        gpt55
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASONING_LOW,
            REASONING_MEDIUM,
            REASONING_HIGH,
            REASONING_XHIGH
        ]
    );

    let gpt55_fast = ModelDescriptor::from(
        lookup_provider_model(PROVIDER_CURSOR, "gpt-5.5-fast")
            .expect("cursor catalog should still resolve retired gpt-5.5-fast"),
    );
    assert_eq!(
        gpt55_fast.default_reasoning.as_deref(),
        Some(REASONING_MEDIUM)
    );
    assert_eq!(gpt55_fast.supported_reasoning.len(), 4);
}

#[test]
fn claude_haiku_does_not_advertise_reasoning_effort() {
    let haiku = lookup_provider_model(PROVIDER_ANTHROPIC, "claude-haiku-4-5-20251001").unwrap();

    assert_eq!(haiku.default_reasoning, REASONING_NONE);
    assert!(haiku.supported_reasoning.is_empty());

    let descriptor = ModelDescriptor::from(haiku);
    assert_eq!(descriptor.default_reasoning, None);
    assert!(descriptor.supported_reasoning.is_empty());
}

#[test]
fn openai_context_windows_match_current_catalog_values() {
    let gpt55 = lookup_provider_model(PROVIDER_OPENAI, "gpt-5.5").unwrap();
    assert_eq!(gpt55.context_window, 272_000);
    assert_eq!(gpt55.max_context_window, 272_000);
    assert_eq!(gpt55.auto_compact_token_limit, 244_800);

    let mini = lookup_provider_model(PROVIDER_OPENAI, "gpt-5.4-mini").unwrap();
    assert_eq!(mini.context_window, 400_000);
    assert_eq!(mini.max_context_window, 400_000);
    assert_eq!(mini.auto_compact_token_limit, 360_000);

    let spark = lookup_provider_model(PROVIDER_CODEX, "gpt-5.3-codex-spark").unwrap();
    assert_eq!(spark.provider, PROVIDER_CODEX);
    assert_eq!(spark.context_window, 128_000);
    assert_eq!(spark.max_context_window, 128_000);
    assert_eq!(spark.auto_compact_token_limit, 115_200);
}
