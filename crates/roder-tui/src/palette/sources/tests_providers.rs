use roder_api::inference::{HostedWebSearchMode, ProviderAuthType};
use roder_api::marketplace::{
    MarketplaceDescriptor, MarketplaceKind, MarketplaceSource, MarketplaceState,
};
use roder_api::remote_runner::RunnerCapabilities;
use roder_api::speech::{SpeechCapabilities, SpeechModelDescriptor};
use roder_api::subagents::SubagentPermissionMode;
use roder_protocol::{
    AgentDescriptor, RunnerProviderDescriptor, RunnerStatus, RunnersListResult,
    SearchIndexSettings, ShellSettings, SpeechProviderDescriptor, SpeechProvidersListResult,
    WebSearchSettings,
};

use super::super::PaletteAction;
use super::*;
use crate::theme::ThemeEntry;

#[test]
fn settings_source_maps_external_web_search_providers_to_actions() {
    let source = settings_source(
        &WebSearchSettings {
            mode: HostedWebSearchMode::Cached,
            external_enabled: true,
            external_provider: Some("tavily".to_string()),
            providers: vec![
                roder_protocol::WebSearchProviderStatus {
                    id: "tavily".to_string(),
                    enabled: true,
                    configured: true,
                    api_key_saved: false,
                    api_key_env: Some("TAVILY_API_KEY".to_string()),
                    api_key_env_set: true,
                    active: true,
                },
                roder_protocol::WebSearchProviderStatus {
                    id: "firecrawl".to_string(),
                    enabled: false,
                    configured: false,
                    api_key_saved: false,
                    api_key_env: Some("FIRECRAWL_API_KEY".to_string()),
                    api_key_env_set: false,
                    active: false,
                },
            ],
        },
        &SearchIndexSettings { enabled: true },
        &ShellSettings {
            shell: "bash".to_string(),
            options: vec!["bash".to_string()],
        },
        None,
        None,
        None,
    );
    let entries = source.entries();

    let active = entries
        .iter()
        .find(|entry| entry.action == PaletteAction::SetWebSearchProvider("tavily".to_string()))
        .expect("tavily provider row");
    assert!(active.item.title.contains("(active)"));
    assert!(
        active
            .item
            .subtitle
            .as_deref()
            .unwrap()
            .contains("API key from TAVILY_API_KEY")
    );

    assert!(
        !entries.iter().any(|entry| {
            matches!(entry.action, PaletteAction::SetWebSearchMode(_))
                && entry.item.title.contains("(active)")
        }),
        "a hosted mode is not active while an external provider is"
    );

    let firecrawl = entries
        .iter()
        .find(|entry| entry.action == PaletteAction::SetWebSearchProvider("firecrawl".to_string()))
        .expect("firecrawl provider row");
    assert!(
        firecrawl
            .item
            .subtitle
            .as_deref()
            .unwrap()
            .contains("paste API key or set FIRECRAWL_API_KEY")
    );
}

#[test]
fn settings_source_maps_speech_models_to_voice_model_actions() {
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
            options: vec!["bash".to_string()],
        },
        Some(&SpeechProvidersListResult {
            providers: vec![SpeechProviderDescriptor {
                id: "openai-speech".to_string(),
                name: "OpenAI".to_string(),
                description: Some("OpenAI speech models".to_string()),
                auth_type: ProviderAuthType::ApiKey,
                auth_label: Some("OPENAI_API_KEY".to_string()),
                authenticated: true,
                auth_detail: None,
                recommended: true,
                sort_order: 0,
                capabilities: SpeechCapabilities::default(),
                models: vec![SpeechModelDescriptor {
                    id: "gpt-4o-transcribe".to_string(),
                    name: "GPT-4o Transcribe".to_string(),
                    description: Some("High accuracy transcription".to_string()),
                    capabilities: SpeechCapabilities::default(),
                }],
            }],
        }),
        Some("openai-speech"),
        Some("gpt-4o-transcribe"),
    );
    let entries = source.entries();
    let voice = entries
        .iter()
        .find(|entry| entry.item.id == "voice:openai-speech:gpt-4o-transcribe")
        .expect("voice model row");

    assert_eq!(
        voice.action,
        PaletteAction::SetVoiceModel {
            provider: "openai-speech".to_string(),
            model: "gpt-4o-transcribe".to_string()
        }
    );
    assert!(voice.item.title.contains("(active)"));
    assert!(voice.item.keywords.contains(&"dictation".to_string()));
}

#[test]
fn settings_source_exposes_read_only_automations_status_action() {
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
    let automations = entries
        .iter()
        .find(|entry| entry.item.id == "settings:automations")
        .expect("automations status palette row");

    assert_eq!(automations.item.title, "Automations status");
    assert_eq!(automations.action, PaletteAction::ShowAutomationsStatus);
    assert!(
        automations
            .item
            .subtitle
            .as_ref()
            .unwrap()
            .contains("without enabling")
    );
}

#[test]
fn remote_source_opens_remote_command() {
    let source = remote_source();
    assert_eq!(source.entries()[0].item.title, "Remote control");
    assert_eq!(
        source.entries()[0].action,
        PaletteAction::InsertComposerText("/remote".to_string())
    );
}

#[test]
fn roadmap_source_opens_mode_and_seeds_specific_plan_command() {
    let source = roadmap_source();
    assert_eq!(source.entries()[0].item.title, "Roadmaps: open manager");
    assert_eq!(source.entries()[0].action, PaletteAction::OpenRoadmapMode);
    assert_eq!(
        source.entries()[1].action,
        PaletteAction::InsertComposerText("/roadmap ".to_string())
    );
}

#[test]
fn marketplace_source_exposes_install_add_search_and_plugin_rows() {
    let source = marketplace_source(&[MarketplaceDescriptor {
        id: "cursor-local".to_string(),
        kind: MarketplaceKind::Cursor,
        display_name: "Cursor Local".to_string(),
        source: MarketplaceSource::LocalPath {
            path: "/tmp/cursor".to_string(),
        },
        homepage: None,
        owner_name: None,
        owner_email: None,
        description: None,
        is_default: false,
        enabled: true,
        state: MarketplaceState::Installed,
        last_refreshed_at: None,
        content_hash: None,
    }]);
    let entries = source.entries();
    let titles = entries
        .iter()
        .map(|entry| entry.item.title.as_str())
        .collect::<Vec<_>>();

    assert!(titles.contains(&"Install Claude marketplace"));
    assert!(titles.contains(&"Add custom marketplace"));
    assert!(titles.contains(&"Browse installable plugins"));
    assert!(titles.contains(&"Remove marketplace"));
    assert!(titles.contains(&"Preview plugin install"));
    assert!(titles.contains(&"Install selected plugin variant"));
    assert!(titles.contains(&"Install all plugin variants"));
    assert!(titles.contains(&"List installed plugins"));
    assert!(titles.contains(&"Disable installed plugin"));
    assert!(titles.contains(&"Uninstall plugin"));
    assert!(titles.iter().any(|title| title.contains("Cursor Local")));
    assert!(entries.iter().any(|entry| entry.action
        == PaletteAction::InsertComposerText(
            "/marketplace add <id> --kind auto --github owner/repo".to_string()
        )));
}

#[test]
fn theme_source_emits_set_theme_action_per_entry() {
    use std::path::PathBuf;
    let entries = vec![
        ThemeEntry {
            id: "default".to_string(),
            display_name: "default".to_string(),
            path: PathBuf::from("themes/default.css"),
        },
        ThemeEntry {
            id: "midnight".to_string(),
            display_name: "midnight".to_string(),
            path: PathBuf::from("themes/midnight.css"),
        },
    ];
    let source = theme_source(&entries, Some("default"));
    let rows = source.entries();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].item.title.contains("(active)"));
    assert_eq!(
        rows[1].action,
        PaletteAction::SetTheme("midnight".to_string())
    );
}

#[test]
fn agent_source_inserts_agent_prompt_seed() {
    let source = agent_source(&[AgentDescriptor {
        agent_type: "explorer".to_string(),
        description: "Read-only explorer".to_string(),
        tools: vec!["read".to_string()],
        model: Some("gpt-test".to_string()),
        permission_mode: SubagentPermissionMode::ReadOnly,
        max_turns: None,
        max_result_chars: None,
    }]);

    assert_eq!(
        source.entries()[0].action,
        PaletteAction::InsertComposerText("Use the explorer subagent to ".to_string())
    );
}

#[test]
fn runner_source_maps_providers_to_select_actions() {
    let source = runner_source(&RunnersListResult {
        active: Some(RunnerStatus {
            destination_id: "unix-local".to_string(),
            provider_id: "unix-local".to_string(),
            state: "active".to_string(),
            session_id: Some("runner-1".to_string()),
        }),
        providers: vec![RunnerProviderDescriptor {
            provider_id: "unix-local".to_string(),
            capabilities: RunnerCapabilities {
                file_read: true,
                file_write: true,
                command_exec: true,
                port_preview: false,
                snapshots: false,
                cancellation: true,
                artifact_export: false,
                mounts: Default::default(),
                pausable: false,
                detachable: false,
            },
            setup_hint: None,
        }],
    });

    let entries = source.entries();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].item.title.contains("(active)"));
    assert_eq!(
        entries[0].action,
        PaletteAction::SelectRunner {
            destination_id: "unix-local".to_string(),
            provider_id: "unix-local".to_string()
        }
    );
}
