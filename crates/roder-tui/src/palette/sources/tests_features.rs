use roder_api::inference::{
    HostedWebSearchMode, InferenceCapabilities, ModelDescriptor, ProviderAuthType,
    ReasoningEffortDescriptor,
};
use roder_protocol::{
    CommandDescriptor, ProviderDescriptor, ProvidersListResult, SearchIndexSettings, ShellSettings,
    WebSearchSettings,
};

use super::super::PaletteAction;
use super::*;

#[test]
fn media_source_lists_image_providers_with_default_models() {
    let source = media_source();
    let entries = source.entries();

    let generic = entries
        .iter()
        .find(|entry| entry.item.id == "media-image")
        .expect("generic image entry");
    assert_eq!(
        generic.action,
        PaletteAction::InsertComposerText("/imagegen ".to_string())
    );

    let openai = entries
        .iter()
        .find(|entry| entry.item.id == "media-image-openai")
        .expect("openai image entry");
    assert!(
        openai
            .item
            .subtitle
            .as_deref()
            .unwrap()
            .contains("gpt-image-2.6-flare")
    );
    assert_eq!(
        openai.action,
        PaletteAction::InsertComposerText(
            "/imagegen --provider openai --model gpt-image-2.6-flare ".to_string()
        )
    );

    let google = entries
        .iter()
        .find(|entry| entry.item.id == "media-image-google")
        .expect("google image entry");
    assert!(
        google
            .item
            .subtitle
            .as_deref()
            .unwrap()
            .contains("Nano Banana 3")
    );
    assert!(
        google
            .item
            .keywords
            .iter()
            .any(|keyword| keyword == "nano banana 3")
    );
}

#[test]
fn command_source_runs_command_by_name() {
    let source = command_source(&[CommandDescriptor {
        name: "review".to_string(),
        description: Some("Review code".to_string()),
        argument_hint: None,
        source: "workspace".to_string(),
        model: None,
        agent: None,
        has_shell_includes: false,
        has_url_includes: false,
        workflow: false,
    }]);

    assert_eq!(source.entries()[0].item.title, "/review");
    assert_eq!(
        source.entries()[0].action,
        PaletteAction::SendCommand("review".to_string())
    );
}

#[test]
fn file_source_inserts_at_file_mentions() {
    let root = std::env::temp_dir().join(format!("roder-tui-file-source-{}", std::process::id()));
    let nested = root.join("src");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("lib.rs"), "fn main() {}").unwrap();

    let source = file_source(&root);
    let entries = source.entries();
    let entry = entries
        .iter()
        .find(|entry| entry.item.title == "src/lib.rs")
        .expect("file entry");
    assert_eq!(entry.source_id, "files");
    assert_eq!(
        entry.action,
        PaletteAction::InsertComposerText("@src/lib.rs ".to_string())
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn model_source_maps_provider_models_to_switch_actions() {
    let source = model_source(&ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "mock".to_string(),
        active_model: "mock-small".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![
            ProviderDescriptor {
                id: "mock".to_string(),
                name: "Mock".to_string(),
                description: Some("Local".to_string()),
                auth_type: ProviderAuthType::None,
                auth_label: None,
                authenticated: true,
                auth_detail: None,
                recommended: false,
                sort_order: 0,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "mock-small".to_string(),
                    name: "Mock Small".to_string(),
                    context_window: None,
                    default_reasoning: Some("medium".to_string()),
                    supported_reasoning: Vec::new(),
                }],
            },
            ProviderDescriptor {
                id: "openrouter".to_string(),
                name: "OpenRouter".to_string(),
                description: Some("Router".to_string()),
                auth_type: ProviderAuthType::ApiKey,
                auth_label: Some("OPENROUTER_API_KEY".to_string()),
                authenticated: true,
                auth_detail: None,
                recommended: true,
                sort_order: 18,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "x-ai/grok-4.6".to_string(),
                    name: "Grok 4.6".to_string(),
                    context_window: Some(500_000),
                    default_reasoning: Some("high".to_string()),
                    supported_reasoning: Vec::new(),
                }],
            },
        ],
    });

    assert_eq!(
        source.entries()[0].action,
        PaletteAction::SwitchModel {
            provider: "mock".to_string(),
            model: "mock-small".to_string(),
            reasoning: None,
        }
    );
    assert!(
        source.entries().iter().any(|entry| {
            entry.action
                == PaletteAction::SwitchModel {
                    provider: "openrouter".to_string(),
                    model: "x-ai/grok-4.6".to_string(),
                    reasoning: None,
                }
        }),
        "slash-bearing OpenRouter model id should stay in the model field"
    );
}

#[test]
fn model_source_omits_unconfigured_provider_models() {
    let source = model_source(&ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "codex".to_string(),
        active_model: "gpt-5.5".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![
            ProviderDescriptor {
                id: "codex".to_string(),
                name: "Codex".to_string(),
                description: None,
                auth_type: ProviderAuthType::OAuth,
                auth_label: None,
                authenticated: true,
                auth_detail: None,
                recommended: true,
                sort_order: 0,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "gpt-5.5".to_string(),
                    name: "GPT-5.5".to_string(),
                    context_window: None,
                    default_reasoning: None,
                    supported_reasoning: Vec::new(),
                }],
            },
            ProviderDescriptor {
                id: "openrouter".to_string(),
                name: "OpenRouter".to_string(),
                description: None,
                auth_type: ProviderAuthType::ApiKey,
                auth_label: None,
                authenticated: false,
                auth_detail: None,
                recommended: false,
                sort_order: 1,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "x-ai/grok-4.6".to_string(),
                    name: "Grok 4.6".to_string(),
                    context_window: None,
                    default_reasoning: None,
                    supported_reasoning: Vec::new(),
                }],
            },
        ],
    });

    let entries = source.entries();
    let providers: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.action {
            PaletteAction::SwitchModel { provider, .. } => Some(provider.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(providers, vec!["codex"]);
}

#[test]
fn model_source_keeps_active_provider_when_it_is_not_configured() {
    let source = model_source(&ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "openrouter".to_string(),
        active_model: "x-ai/grok-4.6".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![
            ProviderDescriptor {
                id: "openai".to_string(),
                name: "OpenAI".to_string(),
                description: None,
                auth_type: ProviderAuthType::ApiKey,
                auth_label: None,
                authenticated: false,
                auth_detail: None,
                recommended: false,
                sort_order: 0,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "gpt-5.5".to_string(),
                    name: "GPT-5.5".to_string(),
                    context_window: None,
                    default_reasoning: None,
                    supported_reasoning: Vec::new(),
                }],
            },
            ProviderDescriptor {
                id: "openrouter".to_string(),
                name: "OpenRouter".to_string(),
                description: None,
                auth_type: ProviderAuthType::ApiKey,
                auth_label: None,
                authenticated: false,
                auth_detail: None,
                recommended: false,
                sort_order: 1,
                capabilities: InferenceCapabilities::text_only(),
                models: vec![ModelDescriptor {
                    id: "x-ai/grok-4.6".to_string(),
                    name: "Grok 4.6".to_string(),
                    context_window: None,
                    default_reasoning: None,
                    supported_reasoning: Vec::new(),
                }],
            },
        ],
    });

    let entries = source.entries();
    let providers: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.action {
            PaletteAction::SwitchModel { provider, .. } => Some(provider.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(providers, vec!["openrouter"]);
}

#[test]
fn model_source_shows_catalog_when_nothing_is_configured() {
    let source = model_source(&ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "missing".to_string(),
        active_model: "gpt-5.5".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![ProviderDescriptor {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            auth_label: None,
            authenticated: false,
            auth_detail: None,
            recommended: false,
            sort_order: 0,
            capabilities: InferenceCapabilities::text_only(),
            models: vec![ModelDescriptor {
                id: "gpt-5.5".to_string(),
                name: "GPT-5.5".to_string(),
                context_window: None,
                default_reasoning: None,
                supported_reasoning: Vec::new(),
            }],
        }],
    });

    assert!(source.entries().iter().any(|entry| {
        entry.action
            == PaletteAction::SwitchModel {
                provider: "openai".to_string(),
                model: "gpt-5.5".to_string(),
                reasoning: None,
            }
    }));
}

#[test]
fn model_source_expands_max_thinking_when_advertised() {
    let source = model_source(&ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "codex".to_string(),
        active_model: "gpt-5.6-sol".to_string(),
        active_reasoning: "low".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![ProviderDescriptor {
            id: "codex".to_string(),
            name: "Codex".to_string(),
            description: None,
            auth_type: ProviderAuthType::OAuth,
            auth_label: None,
            authenticated: true,
            auth_detail: None,
            recommended: true,
            sort_order: 0,
            capabilities: InferenceCapabilities::coding_agent_default(),
            models: vec![ModelDescriptor {
                id: "gpt-5.6-sol".to_string(),
                name: "GPT-5.6-Sol".to_string(),
                context_window: Some(272_000),
                default_reasoning: Some("low".to_string()),
                supported_reasoning: vec![
                    ReasoningEffortDescriptor {
                        effort: "xhigh".to_string(),
                        description: "Extra high".to_string(),
                    },
                    ReasoningEffortDescriptor {
                        effort: "max".to_string(),
                        description: "Maximum reasoning depth for the hardest problems".to_string(),
                    },
                    ReasoningEffortDescriptor {
                        effort: "ultra".to_string(),
                        description: "Maximum reasoning with automatic task delegation".to_string(),
                    },
                ],
            }],
        }],
    });

    let entries = source.entries();
    let efforts: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.action {
            PaletteAction::SwitchModel {
                reasoning: Some(effort),
                ..
            } => Some(effort.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        efforts.contains(&"max"),
        "palette should expose max thinking when the model advertises it; got {efforts:?}"
    );
    assert!(
        efforts.contains(&"ultra"),
        "palette should also expose ultra when advertised; got {efforts:?}"
    );
    assert!(
        entries.iter().any(|entry| {
            entry.item.title.contains("· max") || entry.item.id.ends_with(":max")
        }),
        "max row title/id should be visible in the palette list"
    );
}

#[test]
fn settings_source_maps_search_index_and_web_search_modes_to_actions() {
    let source = settings_source(
        &WebSearchSettings {
            mode: HostedWebSearchMode::Cached,
            external_enabled: false,
            external_provider: None,
            providers: Vec::new(),
        },
        &SearchIndexSettings { enabled: true },
        &ShellSettings {
            shell: "bash".to_string(),
            options: vec!["zsh".to_string(), "bash".to_string()],
        },
        None,
        None,
        None,
    );
    let entries = source.entries();

    let active_search_index = entries
        .iter()
        .find(|entry| matches!(entry.action, PaletteAction::SetSearchIndexEnabled(true)))
        .expect("enabled search index row");
    assert!(active_search_index.item.title.contains("(active)"));
    assert_eq!(
        entries
            .iter()
            .find(|entry| matches!(entry.action, PaletteAction::SetSearchIndexEnabled(false)))
            .unwrap()
            .action,
        PaletteAction::SetSearchIndexEnabled(false),
    );
    let active_web_search = entries
        .iter()
        .find(|entry| {
            matches!(
                entry.action,
                PaletteAction::SetWebSearchMode(HostedWebSearchMode::Cached)
            )
        })
        .expect("cached web search row");
    assert!(active_web_search.item.title.contains("(active)"));
    assert_eq!(
        entries
            .iter()
            .find(|entry| {
                matches!(
                    entry.action,
                    PaletteAction::SetWebSearchMode(HostedWebSearchMode::Live)
                )
            })
            .unwrap()
            .action,
        PaletteAction::SetWebSearchMode(HostedWebSearchMode::Live),
    );
    let active_shell = entries
        .iter()
        .find(|entry| entry.action == PaletteAction::SetShell("bash".to_string()))
        .expect("active shell row");
    assert!(active_shell.item.title.contains("(active)"));
    assert_eq!(
        entries.last().unwrap().action,
        PaletteAction::OpenSkillsManager
    );
}
