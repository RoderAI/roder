use roder_api::inference::HostedWebSearchMode;
use roder_protocol::{
    SearchIndexSettings, ShellSettings, SpeechProvidersListResult, WebSearchProviderStatus,
    WebSearchSettings,
};

use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};
use super::web_search_mode_id;

/// Where the provider's API key comes from, or how to add one.
pub(crate) fn web_search_key_status(status: &WebSearchProviderStatus) -> String {
    match &status.api_key_env {
        _ if status.api_key_saved => "saved API key".to_string(),
        Some(env) if status.api_key_env_set => format!("API key from {env}"),
        _ if status.configured => "API key configured".to_string(),
        Some(env) if status.active => format!("off: paste API key or set {env}"),
        Some(env) => format!("paste API key or set {env}"),
        None => "paste API key".to_string(),
    }
}

pub fn settings_source(
    web_search: &WebSearchSettings,
    search_index: &SearchIndexSettings,
    shell: &ShellSettings,
    speech: Option<&SpeechProvidersListResult>,
    active_voice_provider: Option<&str>,
    active_voice_model: Option<&str>,
) -> StaticPaletteSource {
    let search_index_items = [
        (
            true,
            "Instant regex search: Enabled",
            "Use the local fastregex index for grep when it can narrow candidates",
        ),
        (
            false,
            "Instant regex search: Disabled",
            "Always scan files directly for grep",
        ),
    ];
    let web_search_items = [
        (
            HostedWebSearchMode::Cached,
            "Web search provider: Codex cached",
            "Use Codex/OpenAI hosted web search over cached content",
        ),
        (
            HostedWebSearchMode::Live,
            "Web search provider: Codex live",
            "Use Codex/OpenAI hosted web search with live internet access",
        ),
        (
            HostedWebSearchMode::Disabled,
            "Web search provider: Disabled",
            "Do not send the hosted web_search tool to the provider",
        ),
    ];
    let voice_items = speech
        .into_iter()
        .flat_map(|speech| speech.providers.iter())
        .flat_map(|provider| {
            provider.models.iter().map(move |model| {
                let active = active_voice_provider == Some(provider.id.as_str())
                    && active_voice_model == Some(model.id.as_str());
                let active_suffix = if active { " (active)" } else { "" };
                let subtitle = voice_model_subtitle(provider, model);
                (
                    PaletteItem {
                        id: format!("voice:{}:{}", provider.id, model.id),
                        title: format!(
                            "Voice model: {} / {}{active_suffix}",
                            provider.name, model.name
                        ),
                        subtitle,
                        keywords: vec![
                            "voice".to_string(),
                            "speech".to_string(),
                            "dictation".to_string(),
                            "transcribe".to_string(),
                            provider.id.clone(),
                            provider.name.clone(),
                            model.id.clone(),
                            model.name.clone(),
                        ],
                        icon: Some('V'),
                    },
                    PaletteAction::SetVoiceModel {
                        provider: provider.id.clone(),
                        model: model.id.clone(),
                    },
                )
            })
        });

    StaticPaletteSource::new(
        "settings",
        "Settings",
        search_index_items
            .into_iter()
            .map(|(enabled, title, subtitle)| {
                let active_suffix = if enabled == search_index.enabled {
                    " (active)"
                } else {
                    ""
                };
                (
                    PaletteItem {
                        id: format!(
                            "search_index:{}",
                            if enabled { "enabled" } else { "disabled" }
                        ),
                        title: format!("{title}{active_suffix}"),
                        subtitle: Some(subtitle.to_string()),
                        keywords: vec![
                            "instant".to_string(),
                            "regex".to_string(),
                            "search".to_string(),
                            "grep".to_string(),
                            "index".to_string(),
                        ],
                        icon: Some('I'),
                    },
                    PaletteAction::SetSearchIndexEnabled(enabled),
                )
            })
            .chain(web_search_items.into_iter().map(|(mode, title, subtitle)| {
                let active_suffix = if mode == web_search.mode && !web_search.external_enabled {
                    " (active)"
                } else {
                    ""
                };
                (
                    PaletteItem {
                        id: format!("web_search:{}", web_search_mode_id(mode)),
                        title: format!("{title}{active_suffix}"),
                        subtitle: Some(subtitle.to_string()),
                        keywords: vec![
                            "web".to_string(),
                            "search".to_string(),
                            "provider".to_string(),
                            web_search_mode_id(mode).to_string(),
                        ],
                        icon: Some('~'),
                    },
                    PaletteAction::SetWebSearchMode(mode),
                )
            }))
            .chain(web_search.providers.iter().map(|status| {
                let active_suffix = if status.active { " (active)" } else { "" };
                let key = web_search_key_status(status);
                let mut name = status.id.clone();
                if let Some(first) = name.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                (
                    PaletteItem {
                        id: format!("web_search_provider:{}", status.id),
                        title: format!("Web search provider: {name} (external){active_suffix}"),
                        subtitle: Some(format!("Set its API key or use it for web search ({key})")),
                        keywords: vec![
                            "web".to_string(),
                            "search".to_string(),
                            "provider".to_string(),
                            "external".to_string(),
                            status.id.clone(),
                        ],
                        icon: Some('~'),
                    },
                    PaletteAction::SetWebSearchProvider(status.id.clone()),
                )
            }))
            .chain(shell.options.iter().cloned().map(|choice| {
                let active_suffix = if choice == shell.shell {
                    " (active)"
                } else {
                    ""
                };
                (
                    PaletteItem {
                        id: format!("shell:{choice}"),
                        title: format!("Shell command shell: {choice}{active_suffix}"),
                        subtitle: Some(
                            "Choose the shell used by shell and default exec_command calls"
                                .to_string(),
                        ),
                        keywords: vec![
                            "shell".to_string(),
                            "command".to_string(),
                            "exec".to_string(),
                            "bash".to_string(),
                            "zsh".to_string(),
                            "fish".to_string(),
                        ],
                        icon: Some('$'),
                    },
                    PaletteAction::SetShell(choice),
                )
            }))
            .chain(voice_items)
            .chain(std::iter::once((
                PaletteItem {
                    id: "settings:automations".to_string(),
                    title: "Automations status".to_string(),
                    subtitle: Some(
                        "Read app-server scheduler and run counts without enabling scheduling"
                            .to_string(),
                    ),
                    keywords: vec![
                        "automations".to_string(),
                        "scheduler".to_string(),
                        "runs".to_string(),
                        "status".to_string(),
                    ],
                    icon: Some('A'),
                },
                PaletteAction::ShowAutomationsStatus,
            )))
            .chain(std::iter::once((
                PaletteItem {
                    id: "settings:skills".to_string(),
                    title: "Skills manager".to_string(),
                    subtitle: Some("Manage skill enabled state and exposure".to_string()),
                    keywords: vec![
                        "skills".to_string(),
                        "manager".to_string(),
                        "built-in".to_string(),
                        "exposure".to_string(),
                    ],
                    icon: Some('$'),
                },
                PaletteAction::OpenSkillsManager,
            )))
            .collect(),
    )
}

fn voice_model_subtitle(
    provider: &roder_protocol::SpeechProviderDescriptor,
    model: &roder_api::speech::SpeechModelDescriptor,
) -> Option<String> {
    let mut parts = Vec::new();
    if !provider.authenticated {
        parts.push("not authenticated".to_string());
    }
    if let Some(description) = model
        .description
        .as_deref()
        .or(provider.description.as_deref())
        .filter(|description| !description.trim().is_empty())
    {
        parts.push(description.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" - "))
    }
}
