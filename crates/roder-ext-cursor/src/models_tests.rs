use super::discovery::{
    AvailableModel, TooltipData, clean_display_name, context_window_from_text,
    is_appendable_base_id, merge_live_into_catalog, picker_effort_token,
};
use super::*;

#[test]
fn base_model_id_strips_effort_thinking_and_fast_suffixes() {
    assert_eq!(base_model_id("claude-opus-4-8"), "claude-opus-4-8");
    assert_eq!(base_model_id("claude-opus-4-8-high"), "claude-opus-4-8");
    assert_eq!(
        base_model_id("claude-opus-4-8-thinking-high-fast"),
        "claude-opus-4-8"
    );
    assert_eq!(base_model_id("composer-2.5-fast"), "composer-2.5");
    assert_eq!(base_model_id("gpt-5.5-extra-high"), "gpt-5.5");
    assert_eq!(base_model_id("gpt-5.3-codex-xhigh-fast"), "gpt-5.3-codex");
}

#[test]
fn appendable_filter_rejects_meta_and_namespaced_ids() {
    assert!(is_appendable_base_id("composer-2.5"));
    assert!(!is_appendable_base_id("gpt-5.5"));
    assert!(!is_appendable_base_id("auto"));
    assert!(!is_appendable_base_id("default"));
    assert!(!is_appendable_base_id(
        "accounts/fireworks/models/kimi-k2p5"
    ));
    assert!(!is_appendable_base_id(""));
}

#[test]
fn clean_display_name_drops_trailing_effort_words() {
    assert_eq!(clean_display_name("Opus 4.8 Extra High Fast"), "Opus 4.8");
    assert_eq!(clean_display_name("Composer 2.5"), "Composer 2.5");
    assert_eq!(clean_display_name("GPT-5.5 Low"), "GPT-5.5");
}

#[test]
fn context_window_parses_k_and_m() {
    assert_eq!(
        context_window_from_text("blah 200k context window blah"),
        Some(200_000)
    );
    assert_eq!(
        context_window_from_text("Fable 5 ... 1M context window ..."),
        Some(1_000_000)
    );
    assert_eq!(context_window_from_text("no window here"), None);
}

#[test]
fn cursor_run_model_params_maps_fast_variants_to_wire_id() {
    assert_eq!(
        cursor_run_model_params("composer-2.5-fast"),
        ("composer-2.5".to_string(), true)
    );
    assert_eq!(
        cursor_run_model_params("gpt-5.5-fast"),
        ("gpt-5.5".to_string(), true)
    );
    assert_eq!(
        cursor_run_model_params("composer-2.5"),
        ("composer-2.5".to_string(), false)
    );
}

#[test]
fn finalize_cursor_models_appends_fast_variants() {
    let models = finalize_cursor_models(vec![ModelDescriptor {
        id: "composer-2.5".to_string(),
        name: "Composer 2.5".to_string(),
        context_window: Some(200_000),
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    }]);
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&"composer-2.5-fast"));
}

#[test]
fn enrich_models_from_catalog_backfills_reasoning_metadata() {
    let models = enrich_models_from_catalog(vec![ModelDescriptor {
        id: "claude-opus-4-8".to_string(),
        name: "claude-opus-4-8".to_string(),
        context_window: Some(1_000_000),
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    }]);
    let opus = &models[0];
    assert!(!opus.supported_reasoning.is_empty());
    assert_eq!(opus.default_reasoning.as_deref(), Some("high"));
    assert!(
        opus.supported_reasoning
            .iter()
            .any(|effort| effort.effort == "max"),
        "opus catalog includes max"
    );
}

#[test]
fn enrich_models_from_catalog_restores_max_for_sonnet() {
    let models = enrich_models_from_catalog(vec![ModelDescriptor {
        id: "claude-sonnet-4-6".to_string(),
        name: "claude-sonnet-4-6".to_string(),
        context_window: Some(1_000_000),
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    }]);
    let sonnet = &models[0];
    let efforts: Vec<_> = sonnet
        .supported_reasoning
        .iter()
        .map(|effort| effort.effort.as_str())
        .collect();
    assert!(
        efforts.contains(&"max"),
        "Cursor sonnet must advertise max so thinking menus can offer it; got {efforts:?}"
    );
}

#[test]
fn enrich_models_from_catalog_unions_partial_live_efforts_with_max() {
    let models = enrich_models_from_catalog(vec![ModelDescriptor {
        id: "claude-opus-4-8".to_string(),
        name: "Opus".to_string(),
        context_window: None,
        default_reasoning: Some("high".to_string()),
        // Live picker returned a partial ladder without max.
        supported_reasoning: vec![ReasoningEffortDescriptor {
            effort: "high".to_string(),
            description: "high reasoning".to_string(),
        }],
    }]);
    let efforts: Vec<_> = models[0]
        .supported_reasoning
        .iter()
        .map(|effort| effort.effort.as_str())
        .collect();
    assert!(
        efforts.contains(&"max"),
        "partial live efforts must not drop catalog max; got {efforts:?}"
    );
    assert!(efforts.contains(&"high"));
}

#[test]
fn picker_effort_token_normalizes_cursor_variant_suffixes() {
    assert_eq!(
        picker_effort_token("gpt-5.5-extra-high"),
        Some("xhigh".to_string())
    );
    assert_eq!(
        picker_effort_token("claude-opus-4-8-high"),
        Some("high".to_string())
    );
    assert_eq!(picker_effort_token("composer-2.5-fast"), None);
}

#[test]
fn merge_keeps_curated_models_and_appends_new_base_ids() {
    let live = vec![
        // Already curated -> must NOT duplicate.
        AvailableModel {
            server_model_name: Some("claude-opus-4-8-high".to_string()),
            name: None,
            client_display_name: Some("Opus 4.8".to_string()),
            supports_agent: true,
            tooltip_data: Some(TooltipData {
                markdown_content: "300k context window".to_string(),
            }),
        },
        // Brand new base id -> appended.
        AvailableModel {
            server_model_name: Some("gpt-9-turbo-high".to_string()),
            name: None,
            client_display_name: Some("GPT-9 Turbo High".to_string()),
            supports_agent: true,
            tooltip_data: Some(TooltipData {
                markdown_content: "**GPT-9**<br />500k context window".to_string(),
            }),
        },
        // Non-agent -> ignored.
        AvailableModel {
            server_model_name: Some("embedding-x".to_string()),
            name: None,
            client_display_name: Some("Embedding".to_string()),
            supports_agent: false,
            tooltip_data: None,
        },
    ];
    let merged = merge_live_into_catalog(live);
    let ids: Vec<&str> = merged.iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&"claude-opus-4-8"));
    assert_eq!(
        ids.iter().filter(|id| **id == "claude-opus-4-8").count(),
        1,
        "curated model must not be duplicated by the live variant"
    );
    let gpt9 = merged.iter().find(|m| m.id == "gpt-9-turbo").unwrap();
    assert_eq!(gpt9.name, "GPT-9 Turbo");
    assert_eq!(gpt9.context_window, Some(500_000));
    assert_eq!(gpt9.supported_reasoning.len(), 1);
    assert_eq!(gpt9.supported_reasoning[0].effort, "high");
    assert!(!ids.contains(&"embedding-x"));
}

#[test]
fn fallback_catalog_includes_latest_gemini_and_grok_models() {
    let models = fallback_models();
    let gemini = models
        .iter()
        .find(|model| model.id == "gemini-3.7-flash")
        .expect("Gemini 3.7 Flash in Cursor catalog");
    assert_eq!(gemini.context_window, Some(1_000_000));
    assert_eq!(gemini.default_reasoning.as_deref(), Some("high"));

    let grok = models
        .iter()
        .find(|model| model.id == "grok-4.6")
        .expect("Grok 4.6 in Cursor catalog");
    assert_eq!(grok.context_window, Some(256_000));
    assert_eq!(grok.default_reasoning.as_deref(), Some("high"));
}

fn descriptor(id: &str) -> ModelDescriptor {
    ModelDescriptor {
        id: id.into(),
        name: id.into(),
        context_window: None,
        default_reasoning: None,
        supported_reasoning: vec![],
    }
}

#[test]
fn stale_cached_retirements_and_variants_are_removed() {
    let models = finalize_cursor_models(
        [
            "grok-4.3",
            "grok-4.3-high-fast",
            "gpt-5.5",
            "gpt-5.5-fast",
            "gpt-5.5-high",
            "grok-4.5",
            "grok-4.6",
            "grok-4.7",
        ]
        .into_iter()
        .map(descriptor)
        .collect(),
    );
    assert_eq!(
        models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["grok-4.5", "grok-4.6", "grok-4.7"]
    );
}

#[test]
fn discovery_does_not_resurrect_retired_models() {
    let live = ["grok-4.3", "gpt-5.5-high-fast", "grok-4.7"]
        .into_iter()
        .map(|id| {
            serde_json::from_value::<AvailableModel>(
                serde_json::json!({"serverModelName":id,"supportsAgent":true}),
            )
            .unwrap()
        })
        .collect();
    let models = merge_live_into_catalog(live);
    assert!(models.iter().all(|m| !is_retired_model(&m.id)));
    assert!(models.iter().any(|m| m.id == "grok-4.7"));
    assert!(!fallback_models().iter().any(|m| m.id == "grok-4.3"));
}

#[test]
fn gemini_roster_replaces_stale_preview_and_survives_stale_cache() {
    let ids = [
        "gemini-3.1-pro-preview",
        "gemini-3.1-pro-preview-high",
        "gemini-3.1-pro-preview-customtools",
        "gemini-3.1-pro",
        "gemini-4-argon",
    ];
    let cached = ids.into_iter().map(descriptor).collect();
    let models = finalize_cursor_models(cached);
    assert_eq!(
        models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["gemini-3.1-pro", "gemini-4-argon"]
    );
    let argon = models.iter().find(|m| m.id == "gemini-4-argon").unwrap();
    assert_eq!(argon.context_window, Some(1_000_000));
    assert_eq!(argon.default_reasoning.as_deref(), Some("high"));
    assert_eq!(
        argon
            .supported_reasoning
            .iter()
            .map(|r| r.effort.as_str())
            .collect::<Vec<_>>(),
        ["low", "medium", "high"]
    );
    assert!(!is_appendable_base_id("gemini-3.1-pro-preview"));
    assert!(!is_appendable_base_id("gemini-3.1-pro-preview-customtools"));
    assert!(fallback_models().iter().any(|m| m.id == "gemini-4-argon"));
}
