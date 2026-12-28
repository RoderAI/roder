use super::super::*;

pub(in crate::app) fn provider_options_from_list(
    list: &ProvidersListResult,
) -> Vec<ProviderOption> {
    let mut options = Vec::new();
    for routing_option in &list.routing_options {
        let provider = list
            .providers
            .iter()
            .find(|provider| provider.id == routing_option.baseline.provider);
        options.push(ProviderOption {
            provider_id: routing_option.baseline.provider.clone(),
            provider_name: provider
                .map(|provider| provider.name.clone())
                .unwrap_or_else(|| routing_option.baseline.provider.clone()),
            provider_auth_type: provider
                .map(|provider| provider.auth_type.clone())
                .unwrap_or(ProviderAuthType::None),
            provider_authenticated: provider.is_none_or(|provider| provider.authenticated),
            model_id: routing_option.baseline.model.clone(),
            model_name: String::new(),
            routing_option_id: Some(routing_option.id.clone()),
            label: routing_option.label.clone(),
            context_window: context_window_for_provider_model(
                &routing_option.baseline.provider,
                &routing_option.baseline.model,
            ),
            default_reasoning: routing_option
                .reasoning
                .clone()
                .or_else(|| Some(list.active_reasoning.clone())),
            reasoning_options: Vec::new(),
        });
    }
    for provider in &list.providers {
        if provider.models.is_empty() {
            options.push(ProviderOption {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                provider_auth_type: provider.auth_type.clone(),
                provider_authenticated: provider.authenticated,
                model_id: list.active_model.clone(),
                model_name: String::new(),
                routing_option_id: None,
                label: model_ref_label(&list.active_backend, &provider.id, &list.active_model),
                context_window: context_window_for_provider_model(&provider.id, &list.active_model),
                default_reasoning: Some(list.active_reasoning.clone()),
                reasoning_options: Vec::new(),
            });
            continue;
        }
        for model in &provider.models {
            let model_name = if model.name.is_empty() {
                model.id.clone()
            } else {
                format!("{} ({})", model.id, model.name)
            };
            options.push(ProviderOption {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                provider_auth_type: provider.auth_type.clone(),
                provider_authenticated: provider.authenticated,
                model_id: model.id.clone(),
                model_name: model.name.clone(),
                routing_option_id: None,
                label: model_ref_label(&list.active_backend, &provider.id, &model_name),
                context_window: model
                    .context_window
                    .or_else(|| context_window_for_provider_model(&provider.id, &model.id)),
                default_reasoning: model.default_reasoning.clone(),
                reasoning_options: model.supported_reasoning.clone(),
            });
        }
    }
    options
}

/// Canonical 3-part `<backend>/<provider>/<model_id>` display label.
pub(in crate::app) fn model_ref_label(
    backend_id: &str,
    provider_id: &str,
    model_name: &str,
) -> String {
    let backend = roder_api::normalize_backend_id(backend_id);
    let backend = if backend.is_empty() {
        roder_api::BACKEND_RODER.to_string()
    } else {
        backend
    };
    let provider = provider_id.trim();
    let model = model_name.trim();
    if provider.is_empty() {
        format!("{backend}/{model}")
    } else if model.is_empty() {
        format!("{backend}/{provider}")
    } else {
        format!("{backend}/{provider}/{model}")
    }
}

pub(in crate::app) fn model_selection_mode_label(
    mode: &ModelSelectionMode,
    backend: &str,
    provider: &str,
    model: &str,
) -> String {
    match mode {
        ModelSelectionMode::Auto { label, .. } => label.clone(),
        ModelSelectionMode::Manual { .. } => model_ref_label(backend, provider, model),
    }
}

pub(in crate::app) fn provider_choices_from_list(
    list: &ProvidersListResult,
) -> Vec<ProviderChoice> {
    list.providers
        .iter()
        .map(provider_choice_from_descriptor)
        .collect()
}

pub(in crate::app) fn provider_choice_from_descriptor(
    provider: &ProviderDescriptor,
) -> ProviderChoice {
    ProviderChoice {
        provider_id: provider.id.clone(),
        name: provider.name.clone(),
        description: provider.description.clone(),
        auth_type: provider.auth_type.clone(),
        authenticated: provider.authenticated,
        auth_detail: provider.auth_detail.clone(),
        default_model: provider.models.first().map(|model| model.id.clone()),
        recommended: provider.recommended,
    }
}

pub(in crate::app) fn main_provider_menu_items() -> Vec<ProviderMenuItem> {
    vec![
        ProviderMenuItem::Models,
        ProviderMenuItem::AgentBackends,
        ProviderMenuItem::Providers,
        ProviderMenuItem::Settings,
        ProviderMenuItem::RoadmapMode,
        ProviderMenuItem::RunnerSettings,
        ProviderMenuItem::ResumeThreads,
        ProviderMenuItem::WebSearchSettings,
        ProviderMenuItem::ImageModelSettings,
        ProviderMenuItem::SpinnerSettings,
        ProviderMenuItem::ThemesSettings,
        ProviderMenuItem::McpServers,
        ProviderMenuItem::MarketplacesSettings,
    ]
}

pub(in crate::app) fn runner_menu_items(runners: &RunnersListResult) -> Vec<ProviderMenuItem> {
    runners
        .providers
        .iter()
        .map(|provider| {
            let destination_id = provider.provider_id.clone();
            let provider_id = provider.provider_id.clone();
            ProviderMenuItem::Runner {
                destination_id,
                provider_id,
                label: runner_menu_label(provider, runners.active.as_ref()),
            }
        })
        .chain(std::iter::once(ProviderMenuItem::Back))
        .collect()
}

pub(in crate::app) fn runner_menu_label(
    provider: &roder_protocol::RunnerProviderDescriptor,
    active: Option<&roder_protocol::RunnerStatus>,
) -> String {
    let active_suffix = if active.is_some_and(|status| {
        status.provider_id == provider.provider_id && status.destination_id == provider.provider_id
    }) {
        " (active)"
    } else {
        ""
    };
    // Providers that need setup (e.g. a missing credential env var) show the
    // guidance instead of a capability list that cannot be used yet.
    if let Some(hint) = provider
        .setup_hint
        .as_deref()
        .filter(|hint| !hint.trim().is_empty())
    {
        return format!(
            "{}{} - needs setup: {}",
            provider.provider_id,
            active_suffix,
            truncate(hint, 72)
        );
    }
    format!(
        "{}{} - {}",
        provider.provider_id,
        active_suffix,
        runner_capabilities_label(&provider.capabilities)
    )
}

pub(in crate::app) fn runner_capabilities_label(
    capabilities: &roder_api::remote_runner::RunnerCapabilities,
) -> String {
    let mut labels = Vec::new();
    if capabilities.command_exec {
        labels.push("commands");
    }
    if capabilities.file_read || capabilities.file_write {
        labels.push("files");
    }
    if capabilities.port_preview {
        labels.push("ports");
    }
    if capabilities.snapshots {
        labels.push("snapshots");
    }
    if capabilities.cancellation {
        labels.push("cancel");
    }
    if labels.is_empty() {
        "no capabilities".to_string()
    } else {
        labels.join(", ")
    }
}

pub(in crate::app) fn providers_menu_items(providers: &[ProviderChoice]) -> Vec<ProviderMenuItem> {
    providers
        .iter()
        .cloned()
        .map(ProviderMenuItem::Provider)
        .chain(std::iter::once(ProviderMenuItem::Back))
        .collect()
}

pub(in crate::app) fn settings_menu_items(
    timeline_settings: TimelineSettings,
    search_index_enabled: bool,
    command_shell: &str,
    file_backed_dynamic_context: bool,
) -> Vec<ProviderMenuItem> {
    [
        PolicyMode::Default,
        PolicyMode::AcceptAll,
        PolicyMode::Bypass,
    ]
    .into_iter()
    .map(ProviderMenuItem::DefaultMode)
    .chain([
        ProviderMenuItem::SearchIndexToggle(search_index_enabled),
        ProviderMenuItem::ShellSettings(command_shell.to_string()),
        ProviderMenuItem::VoiceModelSettings,
        ProviderMenuItem::FileBackedDynamicContextToggle(file_backed_dynamic_context),
        ProviderMenuItem::MessageFoldingToggle(timeline_settings.message_folding),
        ProviderMenuItem::StreamAnimationSettings(timeline_settings.stream_animation),
        ProviderMenuItem::Back,
    ])
    .collect()
}

pub(in crate::app) fn picker_model_visible(
    model: &ProviderOption,
    active_provider: Option<&str>,
) -> bool {
    model.routing_option_id.is_some()
        || provider_is_configured_for_picker(
            &model.provider_auth_type,
            model.provider_authenticated,
        )
        || active_provider.is_some_and(|provider_id| provider_id == model.provider_id)
}

/// Models the picker should list. Configured providers (and the active one) win
/// so search is not buried under catalogs the user has not set up. Routing
/// options stay. If that filter would leave no selectable model, keep the full
/// list so a fresh install can still pick something.
pub(in crate::app) fn configured_picker_models(
    models: &[ProviderOption],
    active_provider: Option<&str>,
) -> Vec<ProviderOption> {
    let kept: Vec<ProviderOption> = models
        .iter()
        .filter(|model| picker_model_visible(model, active_provider))
        .cloned()
        .collect();
    if kept.iter().any(|model| model.routing_option_id.is_none()) {
        kept
    } else {
        models.to_vec()
    }
}

pub(in crate::app) fn model_picker_hides_unconfigured(
    models: &[ProviderOption],
    active_provider: Option<&str>,
) -> bool {
    configured_picker_models(models, active_provider).len() < models.len()
}

fn model_rows(option: ProviderOption) -> impl Iterator<Item = ProviderMenuItem> {
    use crate::palette::sources::{ASTRA_PERSISTENT, astra_preset};
    let preset = (option.routing_option_id.is_none()
        && option
            .reasoning_options
            .iter()
            .any(|r| astra_preset(&option.provider_id, &option.model_id, Some(&r.effort))))
    .then(|| {
        let mut preset = option.clone();
        preset.label = format!("{} / {ASTRA_PERSISTENT}", option.provider_name);
        preset.default_reasoning = Some(roder_api::REASONING_PERSISTENT.into());
        preset.reasoning_options.clear();
        ProviderMenuItem::Model(preset)
    });
    std::iter::once(ProviderMenuItem::Model(option)).chain(preset)
}

pub(in crate::app) fn models_menu_items(
    models: &[ProviderOption],
    providers: &[ProviderChoice],
    active_provider: Option<&str>,
    active_backend: AgentBackendChoice,
    available_backends: &[AgentBackendChoice],
) -> Vec<ProviderMenuItem> {
    let visible = configured_picker_models(models, active_provider);
    let hid_unconfigured = visible.len() < models.len();
    let models = visible.as_slice();
    let mut items = Vec::new();
    let mut grouped_provider_ids = HashSet::new();

    for provider in providers {
        let provider_models = models
            .iter()
            .filter(|model| model.provider_id == provider.provider_id)
            .cloned()
            .collect::<Vec<_>>();
        if provider_models.is_empty() {
            continue;
        }

        grouped_provider_ids.insert(provider.provider_id.clone());
        items.push(ProviderMenuItem::Section(provider.name.clone()));
        items.extend(provider_models.into_iter().flat_map(model_rows));
    }

    for model in models {
        if grouped_provider_ids.contains(&model.provider_id) {
            continue;
        }
        let provider_id = model.provider_id.clone();
        let provider_models = models
            .iter()
            .filter(|candidate| candidate.provider_id == provider_id)
            .cloned()
            .collect::<Vec<_>>();

        grouped_provider_ids.insert(provider_id.clone());
        items.push(ProviderMenuItem::Section(provider_id));
        items.extend(provider_models.into_iter().flat_map(model_rows));
    }

    if hid_unconfigured {
        items.push(ProviderMenuItem::Section(
            "Set up more in Providers".to_string(),
        ));
    }
    let alternate_backends: Vec<_> = available_backends
        .iter()
        .copied()
        .filter(|choice| *choice != active_backend)
        .collect();
    if !alternate_backends.is_empty() {
        items.push(ProviderMenuItem::Section("Switch backend".to_string()));
        items.extend(
            alternate_backends
                .into_iter()
                .map(ProviderMenuItem::SwitchBackend),
        );
    }
    items.push(ProviderMenuItem::Back);
    items
}

pub(in crate::app) fn voice_model_menu_items(
    providers: &SpeechProvidersListResult,
) -> Vec<ProviderMenuItem> {
    let mut items = Vec::new();
    for provider in &providers.providers {
        if provider.models.is_empty() {
            continue;
        }
        items.push(ProviderMenuItem::Section(provider.name.clone()));
        items.extend(provider.models.iter().map(|model| {
            ProviderMenuItem::VoiceModel(VoiceModelChoice {
                provider_id: provider.id.clone(),
                model_id: model.id.clone(),
                label: format!("{} / {}", provider.name, model.name),
            })
        }));
    }
    items.push(ProviderMenuItem::Back);
    items
}

/// (score, index, section header, scored matches) for one provider menu section.
pub(in crate::app) type ProviderMenuGroup = (
    i32,
    usize,
    Option<ProviderMenuItem>,
    Vec<(i32, usize, ProviderMenuItem)>,
);

pub(in crate::app) fn filter_provider_menu_items(
    items: &[ProviderMenuItem],
    query: &str,
) -> Vec<ProviderMenuItem> {
    let query = normalize_provider_search_text(query);
    if query.is_empty() {
        return items.to_vec();
    }

    let mut groups: Vec<ProviderMenuGroup> = Vec::new();
    let mut ungrouped: Vec<(i32, usize, ProviderMenuItem)> = Vec::new();
    let mut current_section: Option<ProviderMenuItem> = None;
    let mut current_section_matches: Vec<(i32, usize, ProviderMenuItem)> = Vec::new();

    fn flush_section(
        groups: &mut Vec<ProviderMenuGroup>,
        current_section: &Option<ProviderMenuItem>,
        matches: &mut Vec<(i32, usize, ProviderMenuItem)>,
    ) {
        if matches.is_empty() {
            return;
        }
        matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let group_score = matches
            .first()
            .map(|(score, _, _)| *score)
            .unwrap_or_default();
        let group_index = matches
            .first()
            .map(|(_, index, _)| *index)
            .unwrap_or_default();
        groups.push((
            group_score,
            group_index,
            current_section.clone(),
            std::mem::take(matches),
        ));
    }

    for (index, item) in items.iter().enumerate() {
        if matches!(item, ProviderMenuItem::Section(_)) {
            flush_section(&mut groups, &current_section, &mut current_section_matches);
            current_section = Some(item.clone());
            continue;
        }

        if let Some(score) = provider_menu_match_score(item, &query) {
            if current_section.is_some() {
                current_section_matches.push((score, index, item.clone()));
            } else {
                ungrouped.push((score, index, item.clone()));
            }
        }
    }

    flush_section(&mut groups, &current_section, &mut current_section_matches);

    ungrouped.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    groups.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut filtered = ungrouped
        .into_iter()
        .map(|(_, _, item)| item)
        .collect::<Vec<_>>();
    for (_, _, section, matches) in groups {
        if let Some(section) = section {
            filtered.push(section);
        }
        filtered.extend(matches.into_iter().map(|(_, _, item)| item));
    }
    filtered
}
