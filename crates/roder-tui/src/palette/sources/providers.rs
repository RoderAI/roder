use roder_api::inference::ProviderAuthType;
use roder_api::policy_mode::PolicyMode;
use roder_protocol::{ProvidersListResult, RunnersListResult};

use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};
use super::{policy_mode_description, policy_mode_label};
use crate::theme::{ThemeEntry, ThemeOverrides};

/// A provider is ready for the model picker when it needs no credentials, or
/// those credentials are already configured. Unconfigured catalogs stay out of
/// search so the list is the models the user can actually run.
pub fn provider_is_configured_for_picker(
    auth_type: &ProviderAuthType,
    authenticated: bool,
) -> bool {
    match auth_type {
        ProviderAuthType::None => true,
        ProviderAuthType::ApiKey | ProviderAuthType::OAuth => authenticated,
    }
}

fn picker_providers(providers: &ProvidersListResult) -> Vec<&roder_protocol::ProviderDescriptor> {
    let configured: Vec<_> = providers
        .providers
        .iter()
        .filter(|provider| {
            provider_is_configured_for_picker(&provider.auth_type, provider.authenticated)
                || provider.id == providers.active_provider
        })
        .collect();
    if configured.is_empty() {
        providers.providers.iter().collect()
    } else {
        configured
    }
}

pub fn model_source(providers: &ProvidersListResult) -> StaticPaletteSource {
    let backend_id = providers.active_backend.as_str();
    let mut entries: Vec<_> = providers
        .routing_options
        .iter()
        .map(|route| {
            (
                PaletteItem {
                    id: format!("route:{}", route.id),
                    title: route.label.clone(),
                    subtitle: Some(format!(
                        "{}/{}",
                        route.baseline.provider, route.baseline.model
                    )),
                    keywords: vec!["auto".into(), "routing".into()],
                    icon: Some('*'),
                },
                PaletteAction::SelectModelRoute(route.id.clone()),
            )
        })
        .collect();
    for provider in picker_providers(providers) {
        if provider.models.is_empty() {
            let model = providers.active_model.clone();
            entries.push(model_entry(
                backend_id,
                &provider.id,
                &model,
                &model,
                provider.description.clone(),
                None,
            ));
            continue;
        }
        for model in &provider.models {
            let model_label = if model.name.is_empty() {
                model.id.as_str()
            } else {
                model.name.as_str()
            };
            // Bare model row: opens the thinking submenu when efforts exist.
            let base_subtitle = if model.supported_reasoning.is_empty() {
                provider.description.clone()
            } else {
                Some("Choose thinking effort (max/ultra listed when supported)".to_string())
            };
            entries.push(model_entry(
                backend_id,
                &provider.id,
                &model.id,
                model_label,
                base_subtitle,
                None,
            ));
            // Expand advertised efforts so Max is searchable in the palette.
            for effort in &model.supported_reasoning {
                entries.push(model_entry(
                    backend_id,
                    &provider.id,
                    &model.id,
                    model_label,
                    Some(effort.description.clone()),
                    Some(effort.effort.clone()),
                ));
            }
        }
    }
    StaticPaletteSource::new("models", "Models", entries)
}

pub fn mode_source(active: PolicyMode) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "modes",
        "Modes",
        [
            PolicyMode::Default,
            PolicyMode::AcceptAll,
            PolicyMode::Bypass,
        ]
        .into_iter()
        .map(|mode| {
            let label = policy_mode_label(mode);
            let active_suffix = if mode == active { " (active)" } else { "" };
            (
                PaletteItem {
                    id: label.to_string(),
                    title: format!("{label} mode{active_suffix}"),
                    subtitle: Some(policy_mode_description(mode).to_string()),
                    keywords: vec!["policy".to_string(), "mode".to_string()],
                    icon: Some('>'),
                },
                PaletteAction::SetPolicyMode(mode),
            )
        })
        .collect(),
    )
}

/// Build a palette source that lists every discovered theme. Selecting an
/// entry emits a [`PaletteAction::SetTheme`] which the app handles by reloading
/// the stylesheet live and persisting the choice to `~/.roder/state.toml`.
///
/// `active` is the id of the currently-applied theme (used to label the
/// active row) and is matched case-sensitively against `ThemeEntry::id`.
pub fn theme_source(entries: &[ThemeEntry], active: Option<&str>) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "themes",
        "Themes",
        entries
            .iter()
            .map(|entry| {
                let is_active = active.is_some_and(|a| a == entry.id);
                let active_suffix = if is_active { " (active)" } else { "" };
                let swatch = theme_preview_swatch(&entry.path);
                let subtitle = match swatch {
                    Some(s) => Some(format!("{s}  {}", entry.path.display())),
                    None => Some(entry.path.display().to_string()),
                };
                (
                    PaletteItem {
                        id: entry.id.clone(),
                        title: format!("Theme: {}{active_suffix}", entry.display_name),
                        subtitle,
                        keywords: vec![
                            "theme".to_string(),
                            "css".to_string(),
                            "color".to_string(),
                            entry.id.clone(),
                        ],
                        icon: Some('~'),
                    },
                    PaletteAction::SetTheme(entry.id.clone()),
                )
            })
            .collect(),
    )
}

/// Best-effort 3-cell preview built from a theme's `:root` accent/error/border
/// (or background) variables. Returns a small string of fullblock chars whose
/// hex hints are interpolated into the row subtitle. We deliberately keep
/// this cheap — a parse error returns `None` and the row renders without it.
fn theme_preview_swatch(path: &std::path::Path) -> Option<String> {
    let css = std::fs::read_to_string(path).ok()?;
    let overrides = ThemeOverrides::from_css(&css).ok()?;
    let pick = |name: &str| overrides.color(name);
    let primary = pick("accent")
        .or_else(|| pick("text"))
        .or_else(|| pick("border"));
    let secondary = pick("error").or_else(|| pick("mode-bypass"));
    let tertiary = pick("diff-added").or_else(|| pick("tool"));
    let chunks: Vec<String> = [primary, secondary, tertiary]
        .into_iter()
        .flatten()
        .map(swatch_hint)
        .collect();
    if chunks.is_empty() {
        None
    } else {
        Some(format!("[{}]", chunks.join(" ")))
    }
}

fn swatch_hint(color: ratatui::style::Color) -> String {
    use ratatui::style::Color::*;
    match color {
        Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Indexed(n) => format!("ansi{n}"),
        Reset => "reset".to_string(),
        other => format!("{other:?}").to_lowercase(),
    }
}

pub fn runner_source(runners: &RunnersListResult) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "runners",
        "Runners",
        runners
            .providers
            .iter()
            .map(|provider| {
                let active = runners.active.as_ref().is_some_and(|runner| {
                    runner.provider_id == provider.provider_id
                        && runner.destination_id == provider.provider_id
                });
                let suffix = if active { " (active)" } else { "" };
                (
                    PaletteItem {
                        id: provider.provider_id.clone(),
                        title: format!("Runner: {}{suffix}", provider.provider_id),
                        subtitle: Some(runner_capabilities_summary(provider)),
                        keywords: vec!["runner".to_string(), provider.provider_id.clone()],
                        icon: Some('>'),
                    },
                    PaletteAction::SelectRunner {
                        destination_id: provider.provider_id.clone(),
                        provider_id: provider.provider_id.clone(),
                    },
                )
            })
            .collect(),
    )
}

fn runner_capabilities_summary(provider: &roder_protocol::RunnerProviderDescriptor) -> String {
    let capabilities = &provider.capabilities;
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
    if labels.is_empty() {
        "No advertised capabilities".to_string()
    } else {
        labels.join(", ")
    }
}

fn model_entry(
    backend_id: &str,
    provider_id: &str,
    model_id: &str,
    model_label: &str,
    subtitle: Option<String>,
    reasoning: Option<String>,
) -> (PaletteItem, PaletteAction) {
    let backend = if backend_id.trim().is_empty() {
        roder_api::BACKEND_RODER
    } else {
        backend_id.trim()
    };
    let (id, title, keywords) = if let Some(effort) = reasoning.as_deref() {
        (
            format!("{backend}:{provider_id}:{model_id}:{effort}"),
            if super::astra_preset(provider_id, model_id, Some(effort)) {
                format!("{backend}/{provider_id}/{}", super::ASTRA_PERSISTENT)
            } else {
                format!("{backend}/{provider_id}/{model_label} · {effort}")
            },
            vec![
                backend.to_string(),
                provider_id.to_string(),
                model_id.to_string(),
                effort.to_string(),
                "thinking".to_string(),
                "reasoning".to_string(),
            ],
        )
    } else {
        (
            format!("{backend}:{provider_id}:{model_id}"),
            format!("{backend}/{provider_id}/{model_label}"),
            vec![
                backend.to_string(),
                provider_id.to_string(),
                model_id.to_string(),
                "thinking".to_string(),
            ],
        )
    };
    (
        PaletteItem {
            id,
            title,
            subtitle,
            keywords,
            icon: Some('*'),
        },
        PaletteAction::SwitchModel {
            provider: provider_id.to_string(),
            model: model_id.to_string(),
            reasoning,
        },
    )
}
