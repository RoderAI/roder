use super::render::*;
use super::*;
use roder_api::marketplace::{MarketplaceKind, PluginIdentityKey, PluginSource, normalize_slug};

#[test]
fn state_selects_first_plugin() {
    let state = PluginBrowserState::new(vec![sample_plugin()]);
    assert_eq!(state.list_state.selected(), Some(0));
    assert_eq!(
        state.selected_install_target(),
        Some(("claude-local".to_string(), "repo-tools".to_string()))
    );
}

#[test]
fn keymap_installs_with_enter_and_closes_with_escape() {
    let mut state = PluginBrowserState::new(vec![sample_plugin()]);
    assert_eq!(
        state.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        PluginBrowserAction::InstallSelected
    );
    assert_eq!(
        state.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
        PluginBrowserAction::Handled
    );
    assert_eq!(
        state.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
        PluginBrowserAction::InstallAllVariants
    );
    assert_eq!(
        state.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        PluginBrowserAction::Close
    );
}

#[test]
fn dialog_area_uses_most_of_available_space() {
    assert_eq!(ninety_percent_rect(Rect::new(0, 0, 100, 40)).width, 90);
    assert_eq!(ninety_percent_rect(Rect::new(0, 0, 100, 40)).height, 36);
}

#[test]
fn detail_text_includes_preview_posture_and_variant_metadata() {
    let text = plugin_detail_text(&sample_plugin(), Theme::for_terminal());
    let rendered = text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<Vec<_>>()
        .join("");

    assert!(rendered.contains("Selected preview"));
    assert!(rendered.contains("Source "));
    assert!(rendered.contains("Components "));
    assert!(rendered.contains("mcp"));
    assert!(rendered.contains("Recommended "));
}

fn sample_plugin() -> DedupedMarketplacePlugin {
    DedupedMarketplacePlugin {
        identity_key: PluginIdentityKey {
            canonical_slug: normalize_slug("github.com/example/repo-tools"),
            normalized_name: "repo-tools".to_string(),
            repository: Some("https://github.com/example/repo-tools".to_string()),
            homepage_domain: Some("github.com".to_string()),
            author_name: None,
        },
        display_name: "Repo Tools".to_string(),
        description: Some("Repository helper skills".to_string()),
        variants: vec![MarketplacePluginVariant {
            marketplace_id: "claude-local".to_string(),
            plugin_id: "repo-tools".to_string(),
            kind: MarketplaceKind::Claude,
            source: PluginSource::MarketplacePath {
                marketplace_id: "claude-local".to_string(),
                path: "repo-tools".to_string(),
            },
            homepage: Some("https://github.com/example/repo-tools".to_string()),
            category: None,
            tags: Vec::new(),
            component_hints: roder_api::marketplace::PluginComponentHints {
                mcp_servers: true,
                ..Default::default()
            },
            capability_hints: Vec::new(),
            version: None,
            content_hash: None,
            risk: MarketplacePluginRisk::Passive,
        }],
        related_candidates: Vec::new(),
        recommended_variant_key: Some("claude-local:repo-tools".to_string()),
        installed_variants: Vec::new(),
    }
}
