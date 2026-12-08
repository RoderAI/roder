use super::super::*;

#[derive(Debug, Clone)]
pub(in crate::app) struct ProviderOption {
    pub(in crate::app) provider_id: String,
    pub(in crate::app) provider_name: String,
    pub(in crate::app) provider_auth_type: ProviderAuthType,
    pub(in crate::app) provider_authenticated: bool,
    pub(in crate::app) model_id: String,
    pub(in crate::app) model_name: String,
    pub(in crate::app) routing_option_id: Option<String>,
    pub(in crate::app) label: String,
    pub(in crate::app) context_window: Option<u32>,
    pub(in crate::app) default_reasoning: Option<String>,
    pub(in crate::app) reasoning_options: Vec<ReasoningEffortDescriptor>,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct ReasoningOptionChoice {
    pub(in crate::app) provider_id: String,
    pub(in crate::app) model_id: String,
    pub(in crate::app) effort: String,
    pub(in crate::app) description: String,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct VoiceModelChoice {
    pub(in crate::app) provider_id: String,
    pub(in crate::app) model_id: String,
    pub(in crate::app) label: String,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct ProviderChoice {
    pub(in crate::app) provider_id: String,
    pub(in crate::app) name: String,
    pub(in crate::app) description: Option<String>,
    pub(in crate::app) auth_type: ProviderAuthType,
    pub(in crate::app) authenticated: bool,
    pub(in crate::app) auth_detail: Option<String>,
    pub(in crate::app) default_model: Option<String>,
    pub(in crate::app) recommended: bool,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct ProviderAuthFlow {
    pub(in crate::app) provider_id: &'static str,
    pub(in crate::app) display_name: &'static str,
    pub(in crate::app) login_method: &'static str,
    pub(in crate::app) logout_method: &'static str,
}

impl ProviderAuthFlow {
    pub(in crate::app) fn for_provider(provider_id: &str) -> Option<Self> {
        match provider_id {
            "codex" => Some(Self {
                provider_id: "codex",
                display_name: "Codex",
                login_method: "auth/codex/login",
                logout_method: "auth/codex/logout",
            }),
            "supergrok" => Some(Self {
                provider_id: "supergrok",
                display_name: "SuperGrok",
                login_method: "auth/supergrok/login",
                logout_method: "auth/supergrok/logout",
            }),
            "kimi-code" => Some(Self {
                provider_id: "kimi-code",
                display_name: "Kimi Code",
                login_method: "auth/kimi-code/login",
                logout_method: "auth/kimi-code/logout",
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum ProviderPopupScreen {
    Main,
    Providers,
    AgentBackends,
    ApiKey,
    Models,
    Reasoning,
    Settings,
    ContextWindow,
    Runners,
    Spinner,
    WebSearch,
    VoiceModels,
    Shell,
    Resume,
    Themes,
    Marketplaces,
}

#[derive(Debug, Clone)]
pub(in crate::app) enum ProviderMenuItem {
    Section(String),
    PlanModeToggle(bool),
    Models,
    Providers,
    AgentBackends,
    AgentBackend {
        choice: AgentBackendChoice,
        active: bool,
    },
    SwitchBackend(AgentBackendChoice),
    Settings,
    RoadmapMode,
    RunnerSettings,
    SpinnerSettings,
    WebSearchSettings,
    VoiceModelSettings,
    ShellSettings(String),
    ContextWindowSettings(Option<u32>),
    SearchIndexToggle(bool),
    FileBackedDynamicContextToggle(bool),
    MessageFoldingToggle(bool),
    ThemesSettings,
    MarketplacesSettings,
    PluginBrowser,
    ResumeThreads,
    DefaultMode(PolicyMode),
    Spinner(WorkingSpinner),
    WebSearchMode(HostedWebSearchMode),
    WebSearchProvider(WebSearchProviderStatus),
    VoiceModel(VoiceModelChoice),
    ShellChoice(String),
    Provider(ProviderChoice),
    Model(ProviderOption),
    Reasoning(ReasoningOptionChoice),
    Runner {
        destination_id: String,
        provider_id: String,
        label: String,
    },
    Thread(Box<Thread>),
    Theme(String),
    MarketplaceDefault {
        id: &'static str,
        kind: &'static str,
        label: &'static str,
    },
    MarketplaceInstallDefault {
        selection: &'static str,
        label: &'static str,
    },
    Back,
}

impl ProviderMenuItem {
    pub(in crate::app) fn label(&self) -> String {
        match self {
            Self::Section(label) => label.clone(),
            Self::PlanModeToggle(enabled) => {
                format!("Plan mode: {}", if *enabled { "on" } else { "off" })
            }
            Self::Models => "Models".to_string(),
            Self::Providers => "Providers".to_string(),
            Self::AgentBackends => "Agent backend".to_string(),
            Self::AgentBackend { choice, active } => choice.menu_label(*active),
            Self::SwitchBackend(choice) => format!("Switch backend -> {}", choice.id()),
            Self::Settings => "Settings".to_string(),
            Self::RoadmapMode => "Roadmaps".to_string(),
            Self::RunnerSettings => "Runners".to_string(),
            Self::SpinnerSettings => "Working spinner".to_string(),
            Self::WebSearchSettings => "Web search provider".to_string(),
            Self::VoiceModelSettings => "Voice model".to_string(),
            Self::ShellSettings(shell) => format!("Shell command shell: {shell}"),
            Self::ContextWindowSettings(value) => context_settings::setting_label(*value),
            Self::SearchIndexToggle(enabled) => format!(
                "Instant regex search: {}",
                if *enabled { "on" } else { "off" }
            ),
            Self::FileBackedDynamicContextToggle(enabled) => format!(
                "File-backed dynamic context: {}",
                if *enabled { "on" } else { "off" }
            ),
            Self::MessageFoldingToggle(enabled) => format!(
                "Fold long messages: {}",
                if *enabled { "on" } else { "off" }
            ),
            Self::ThemesSettings => "Themes".to_string(),
            Self::MarketplacesSettings => "Plugin marketplaces".to_string(),
            Self::PluginBrowser => "Browse installable plugins".to_string(),
            Self::ResumeThreads => "Resume thread".to_string(),
            Self::DefaultMode(mode) => {
                format!("Default mode: {}", settings_policy_mode_label(*mode))
            }
            Self::Spinner(spinner) => spinner.label().to_string(),
            Self::WebSearchMode(mode) => web_search_mode_label(*mode).to_string(),
            Self::WebSearchProvider(status) => web_search_provider_label(status),
            Self::VoiceModel(choice) => choice.label.clone(),
            Self::ShellChoice(shell) => shell.clone(),
            Self::Provider(provider) => provider.label(),
            Self::Model(option) => option.label.clone(),
            Self::Reasoning(option) => format!("{} - {}", option.effort, option.description),
            Self::Runner { label, .. } => label.clone(),
            Self::Thread(thread) => {
                let workspace = if thread.cwd.trim().is_empty() {
                    "(unknown)".to_string()
                } else {
                    thread.cwd.clone()
                };
                format!(
                    "{} [{}] {}",
                    thread.updated_at,
                    short_id(&thread.id),
                    thread
                        .name
                        .clone()
                        .filter(|title| !title.trim().is_empty())
                        .unwrap_or_else(|| format!("Thread {}", short_id(&thread.id)))
                        + &format!(" - {workspace}")
                )
            }
            Self::Theme(id) => id.clone(),
            Self::MarketplaceDefault { id, kind, label } => format!("{label} - {kind} ({id})"),
            Self::MarketplaceInstallDefault { label, .. } => label.to_string(),
            Self::Back => "Back".to_string(),
        }
    }

    pub(in crate::app) fn is_selectable(&self) -> bool {
        !matches!(self, Self::Section(_))
    }

    pub(in crate::app) fn is_disabled(&self) -> bool {
        match self {
            Self::Provider(provider) => provider.requires_authentication(),
            Self::Model(option) => option.requires_provider_authentication(),
            _ => false,
        }
    }
}

impl ProviderOption {
    pub(in crate::app) fn requires_provider_authentication(&self) -> bool {
        matches!(
            self.provider_auth_type,
            ProviderAuthType::ApiKey | ProviderAuthType::OAuth
        ) && !self.provider_authenticated
    }
}

impl ProviderChoice {
    pub(in crate::app) fn requires_authentication(&self) -> bool {
        matches!(
            self.auth_type,
            ProviderAuthType::ApiKey | ProviderAuthType::OAuth
        ) && !self.authenticated
    }

    pub(in crate::app) fn label(&self) -> String {
        let mut label = self.name.clone();
        if self.recommended {
            label.push_str(" (Recommended)");
        } else if let Some(description) = &self.description {
            label.push_str(&format!(" ({description})"));
        }
        match self.auth_type {
            ProviderAuthType::OAuth if !self.authenticated => {
                label.push_str(" - sign in");
            }
            ProviderAuthType::OAuth if self.auth_detail.is_some() => {
                label.push_str(" - signed in");
            }
            ProviderAuthType::ApiKey if self.authenticated => {
                label.push_str(" - API key configured");
            }
            ProviderAuthType::ApiKey => {
                label.push_str(" - paste API key");
            }
            _ => {}
        }
        label
    }
}

pub(in crate::app) fn normalize_provider_search_text(text: &str) -> String {
    text.trim().to_lowercase()
}

pub(in crate::app) fn provider_menu_match_score(
    item: &ProviderMenuItem,
    query: &str,
) -> Option<i32> {
    if !item.is_selectable() {
        return None;
    }

    match item {
        ProviderMenuItem::Model(option) => model_match_score(option, query),
        ProviderMenuItem::Provider(provider) => provider_choice_match_score(provider, query),
        _ => text_match_score(&item.label(), query),
    }
}

pub(in crate::app) fn provider_choice_match_score(
    provider: &ProviderChoice,
    query: &str,
) -> Option<i32> {
    text_match_score(&provider.provider_id, query)
        .map(|score| score + 20)
        .or_else(|| text_match_score(&provider.name, query))
        .or_else(|| text_match_score(&provider.label(), query))
}

pub(in crate::app) fn model_match_score(option: &ProviderOption, query: &str) -> Option<i32> {
    let model_id_score = text_match_score(&option.model_id, query).map(|score| score + 80);
    let provider_id_score = text_match_score(&option.provider_id, query).map(|score| score + 45);
    let provider_name_score =
        text_match_score(&option.provider_name, query).map(|score| score + 35);
    let label_score = text_match_score(&option.label, query);

    [
        model_id_score,
        provider_id_score,
        provider_name_score,
        label_score,
    ]
    .into_iter()
    .flatten()
    .max()
}

pub(in crate::app) fn text_match_score(text: &str, query: &str) -> Option<i32> {
    let text = text.to_lowercase();
    if text == query {
        return Some(400);
    }
    if text.starts_with(query) {
        return Some(320 - text.len().min(120) as i32);
    }
    if let Some(index) = text.find(query) {
        return Some(220 - index.min(120) as i32);
    }
    fuzzy_word_match_score(&text, query)
}

pub(in crate::app) fn fuzzy_word_match_score(text: &str, query: &str) -> Option<i32> {
    let mut score = 120;
    let mut search_from = 0;
    for token in query.split_whitespace().filter(|token| !token.is_empty()) {
        let haystack = &text[search_from..];
        let index = haystack.find(token)?;
        score -= index.min(40) as i32;
        search_from += index + token.len();
    }
    Some(score)
}

pub(in crate::app) fn provider_menu_item_label_style(
    item: &ProviderMenuItem,
    theme: Theme,
) -> Style {
    if matches!(item, ProviderMenuItem::Section(_)) {
        theme.accent().add_modifier(Modifier::BOLD)
    } else if item.is_disabled() {
        theme.subtle()
    } else {
        theme.text()
    }
}

pub(in crate::app) fn provider_menu_item_marker_style(
    item: &ProviderMenuItem,
    theme: Theme,
) -> Style {
    if item.is_disabled() {
        theme.subtle()
    } else {
        theme.muted()
    }
}

pub(in crate::app) fn provider_menu_item_render_label(item: &ProviderMenuItem) -> String {
    match item {
        ProviderMenuItem::Section(label) => format!("─ {label} ─"),
        _ => item.label(),
    }
}

pub(in crate::app) fn first_selectable_provider_menu_index(
    items: &[ProviderMenuItem],
) -> Option<usize> {
    items.iter().position(ProviderMenuItem::is_selectable)
}

pub(in crate::app) fn provider_search_line(query: &str, theme: Theme) -> Line<'static> {
    let query = query.trim();
    let value = if query.is_empty() {
        Span::styled("type to filter", theme.muted())
    } else {
        Span::styled(query.to_string(), theme.text())
    };
    Line::from(vec![
        Span::styled(" / ", theme.accent()),
        value,
        Span::styled("  ", theme.muted()),
    ])
}

pub(in crate::app) fn provider_api_key_input_line(query: &str, theme: Theme) -> Line<'static> {
    let value = if query.trim().is_empty() {
        Span::styled("paste API key", theme.muted())
    } else {
        Span::styled("[api key hidden]", theme.text())
    };
    Line::from(vec![
        Span::styled(" key ", theme.accent()),
        value,
        Span::styled("  enter save", theme.muted()),
    ])
}

pub(in crate::app) fn provider_api_key_items(
    provider: Option<&ProviderChoice>,
    query: &str,
    theme: Theme,
) -> Vec<ListItem<'static>> {
    let provider_name = provider
        .map(|provider| provider.name.clone())
        .unwrap_or_else(|| "provider".to_string());
    let key_status = if query.trim().is_empty() {
        "waiting for key"
    } else {
        "key pasted"
    };
    vec![
        ListItem::new(Line::from(vec![
            Span::styled("Open ", theme.text()),
            Span::styled(
                provider
                    .map(|provider| provider_api_key_url(&provider.provider_id))
                    .unwrap_or("https://opencode.ai/auth"),
                theme.accent(),
            ),
        ])),
        ListItem::new(Line::from(Span::styled(
            format!("Create or copy a {provider_name} API key, then paste it here."),
            theme.text(),
        ))),
        ListItem::new(Line::from(vec![
            Span::styled("Ctrl+O", theme.accent()),
            Span::styled(" open page  ", theme.muted()),
            Span::styled("Enter", theme.accent()),
            Span::styled(" save  ", theme.muted()),
            Span::styled("Esc", theme.accent()),
            Span::styled(" back", theme.muted()),
        ])),
        ListItem::new(Line::from(Span::styled(key_status, theme.muted()))),
    ]
}

pub(in crate::app) fn provider_api_key_url(provider_id: &str) -> &'static str {
    match provider_id {
        "cursor" => "https://cursor.com/dashboard/integrations",
        "deepseek" => "https://platform.deepseek.com/api_keys",
        "hopper" => "https://withhopper.com/console/keys",
        _ => "https://opencode.ai/auth",
    }
}

pub(in crate::app) fn provider_auth_message(
    display_name: &str,
    logout_method: &str,
    method: &str,
    result: &ProviderAuthResult,
) -> String {
    match (method, result.signed_in, result.account_id.as_deref()) {
        (method, _, _) if method == logout_method => {
            format!("system: signed out of {display_name}.")
        }
        (_, true, Some(account_id)) => {
            format!("system: signed in with {display_name} account {account_id}.")
        }
        (_, true, None) => format!("system: signed in with {display_name}."),
        _ => format!("system: signed out of {display_name}."),
    }
}

pub(in crate::app) fn provider_auth_event(result: &ProviderAuthResult) -> &'static str {
    if result.signed_in {
        "signed in"
    } else {
        "signed out"
    }
}
