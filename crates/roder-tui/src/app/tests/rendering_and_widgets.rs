use super::*;

#[test]
fn web_search_settings_menu_lists_hosted_modes() {
    let items = [
        HostedWebSearchMode::Cached,
        HostedWebSearchMode::Live,
        HostedWebSearchMode::Disabled,
    ]
    .into_iter()
    .map(ProviderMenuItem::WebSearchMode)
    .chain(std::iter::once(ProviderMenuItem::Back))
    .collect::<Vec<_>>();

    assert_eq!(items[0].label(), "Cached hosted");
    assert_eq!(items[1].label(), "Live hosted");
    assert_eq!(items[2].label(), "Disabled");
    assert!(matches!(items[3], ProviderMenuItem::Back));
}

#[test]
fn provider_choices_live_under_providers_submenu() {
    let provider = ProviderChoice {
        provider_id: "codex".to_string(),
        name: "Codex".to_string(),
        description: Some("ChatGPT account provider".to_string()),
        auth_type: ProviderAuthType::OAuth,
        authenticated: false,
        auth_detail: None,
        default_model: Some("gpt-5.5".to_string()),
        recommended: true,
    };

    let main = main_provider_menu_items(std::slice::from_ref(&provider), false);
    assert!(
        !main
            .iter()
            .any(|item| matches!(item, ProviderMenuItem::Provider(_)))
    );

    let submenu = providers_menu_items(&[provider]);
    assert!(matches!(
        submenu.first(),
        Some(ProviderMenuItem::Provider(_))
    ));
    assert!(matches!(submenu.last(), Some(ProviderMenuItem::Back)));
}

#[test]
fn model_menu_groups_models_under_provider_sections() {
    let providers = vec![
        ProviderChoice {
            provider_id: "opencode".to_string(),
            name: "OpenCode Zen".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            authenticated: true,
            auth_detail: None,
            default_model: Some("big-pickle".to_string()),
            recommended: false,
        },
        ProviderChoice {
            provider_id: "opencode-go".to_string(),
            name: "OpenCode Go".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            authenticated: true,
            auth_detail: None,
            default_model: Some("qwen3.6-plus".to_string()),
            recommended: false,
        },
        ProviderChoice {
            provider_id: "anthropic".to_string(),
            name: "Anthropic".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            authenticated: true,
            auth_detail: None,
            default_model: Some("claude-opus-4.1".to_string()),
            recommended: false,
        },
    ];
    let models = vec![
        test_provider_option("opencode", "OpenCode Zen", "big-pickle"),
        test_provider_option("opencode-go", "OpenCode Go", "qwen3.6-plus"),
        test_provider_option("anthropic", "Anthropic", "claude-opus-4.1"),
    ];

    let items = models_menu_items(
        &models,
        &providers,
        None,
        AgentBackendChoice::Roder,
        &AgentBackendChoice::ALL,
    );

    assert!(matches!(
        &items[0],
        ProviderMenuItem::Section(label) if label == "OpenCode Zen"
    ));
    assert!(matches!(
        &items[1],
        ProviderMenuItem::Model(option)
            if option.provider_id == "opencode"
                && option.model_id == "big-pickle"
    ));
    assert!(matches!(
        &items[2],
        ProviderMenuItem::Section(label) if label == "OpenCode Go"
    ));
    assert!(matches!(
        &items[3],
        ProviderMenuItem::Model(option)
            if option.provider_id == "opencode-go"
                && option.model_id == "qwen3.6-plus"
    ));
    assert!(matches!(
        &items[4],
        ProviderMenuItem::Section(label) if label == "Anthropic"
    ));
    assert!(matches!(
        &items[5],
        ProviderMenuItem::Model(option)
            if option.provider_id == "anthropic"
                && option.model_id == "claude-opus-4.1"
    ));
    assert!(matches!(items.last(), Some(ProviderMenuItem::Back)));
}

#[test]
fn provider_menu_filter_matches_labels_case_insensitively() {
    let items = providers_menu_items(&[ProviderChoice {
        provider_id: "codex".to_string(),
        name: "Codex".to_string(),
        description: Some("ChatGPT account provider".to_string()),
        auth_type: ProviderAuthType::OAuth,
        authenticated: false,
        auth_detail: None,
        default_model: Some("gpt-5.5".to_string()),
        recommended: true,
    }]);
    let filtered = filter_provider_menu_items(&items, "CODEX");
    assert_eq!(filtered.len(), 1);
    assert!(
        filtered
            .iter()
            .all(|item| item.label().to_lowercase().contains("codex"))
    );
}

#[test]
fn provider_menu_filter_keeps_models_submenu_searchable() {
    let items = vec![
        ProviderMenuItem::Models,
        ProviderMenuItem::Section("Codex".to_string()),
        ProviderMenuItem::Model(test_provider_option("codex", "Codex", "gpt-5.5")),
    ];
    let filtered = filter_provider_menu_items(&items, "5.5");
    assert_eq!(filtered.len(), 2);
    assert!(matches!(filtered[0], ProviderMenuItem::Section(_)));
    assert!(matches!(filtered[1], ProviderMenuItem::Model(_)));
}

#[test]
fn provider_menu_includes_cursor_composer_model() {
    let providers = vec![ProviderChoice {
        provider_id: "cursor".to_string(),
        name: "Cursor".to_string(),
        description: Some("Cursor Composer via direct AgentService API".to_string()),
        auth_type: ProviderAuthType::ApiKey,
        authenticated: true,
        auth_detail: None,
        default_model: Some("composer-2.5".to_string()),
        recommended: true,
    }];
    let mut model = test_provider_option("cursor", "Cursor", "composer-2.5");
    model.context_window = Some(200_000);
    let models = vec![model];

    let items = models_menu_items(
        &models,
        &providers,
        None,
        AgentBackendChoice::Roder,
        &AgentBackendChoice::ALL,
    );

    assert!(matches!(
        &items[0],
        ProviderMenuItem::Section(label) if label == "Cursor"
    ));
    assert!(matches!(
        &items[1],
        ProviderMenuItem::Model(option)
            if option.provider_id == "cursor"
                && option.model_id == "composer-2.5"
    ));
}

#[test]
fn models_menu_hides_unconfigured_providers() {
    let providers = vec![
        ProviderChoice {
            provider_id: "codex".to_string(),
            name: "Codex".to_string(),
            description: None,
            auth_type: ProviderAuthType::OAuth,
            authenticated: true,
            auth_detail: None,
            default_model: Some("gpt-5.5".to_string()),
            recommended: true,
        },
        ProviderChoice {
            provider_id: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            authenticated: false,
            auth_detail: None,
            default_model: Some("x-ai/grok-4.6".to_string()),
            recommended: false,
        },
    ];
    let mut codex = test_provider_option("codex", "Codex", "gpt-5.5");
    codex.provider_auth_type = ProviderAuthType::OAuth;
    let mut openrouter = test_provider_option("openrouter", "OpenRouter", "x-ai/grok-4.6");
    openrouter.provider_authenticated = false;
    let mut routing = test_provider_option("openrouter", "OpenRouter", "auto-baseline");
    routing.provider_authenticated = false;
    routing.routing_option_id = Some("auto-coding".to_string());

    assert!(model_picker_hides_unconfigured(
        &[codex.clone(), openrouter.clone(), routing.clone()],
        Some("codex"),
    ));
    let items = models_menu_items(
        &[codex, openrouter.clone(), routing],
        &providers,
        Some("codex"),
        AgentBackendChoice::Roder,
        &AgentBackendChoice::ALL,
    );

    assert!(items.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Model(option) if option.model_id == "gpt-5.5"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Model(option) if option.routing_option_id.as_deref() == Some("auto-coding")
    )));
    assert!(!items.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Model(option) if option.model_id == "x-ai/grok-4.6"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Section(label) if label == "Set up more in Providers"
    )));

    let active_only = models_menu_items(
        &[openrouter.clone()],
        &providers[1..],
        Some("openrouter"),
        AgentBackendChoice::Roder,
        &AgentBackendChoice::ALL,
    );
    assert!(active_only.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Model(option) if option.model_id == "x-ai/grok-4.6"
    )));

    let fallback = models_menu_items(
        &[openrouter],
        &providers[1..],
        None,
        AgentBackendChoice::Roder,
        &AgentBackendChoice::ALL,
    );
    assert!(fallback.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Model(option) if option.model_id == "x-ai/grok-4.6"
    )));
    assert!(!fallback.iter().any(|item| matches!(
        item,
        ProviderMenuItem::Section(label) if label == "Set up more in Providers"
    )));
}

#[test]
fn provider_menu_filter_does_not_return_section_headers() {
    let items = vec![
        ProviderMenuItem::Section("OpenCode".to_string()),
        ProviderMenuItem::Model(test_provider_option(
            "opencode-go",
            "OpenCode",
            "qwen3.6-plus",
        )),
    ];

    let filtered = filter_provider_menu_items(&items, "opencode");

    assert_eq!(filtered.len(), 2);
    assert!(matches!(filtered[0], ProviderMenuItem::Section(_)));
    assert!(matches!(filtered[1], ProviderMenuItem::Model(_)));
}

#[test]
fn provider_menu_filter_ranks_model_id_matches_above_provider_matches() {
    let items = vec![
        ProviderMenuItem::Section("OpenAI".to_string()),
        ProviderMenuItem::Model(test_provider_option("openai", "OpenAI", "gpt-5.5")),
        ProviderMenuItem::Model(test_provider_option("openai", "OpenAI", "codex-mini")),
    ];

    let filtered = filter_provider_menu_items(&items, "codex");

    assert_eq!(filtered.len(), 2);
    assert!(matches!(filtered[0], ProviderMenuItem::Section(_)));
    assert!(matches!(
        &filtered[1],
        ProviderMenuItem::Model(option) if option.model_id == "codex-mini"
    ));
}

#[test]
fn provider_menu_filter_keeps_provider_grouping_for_matching_models() {
    let items = vec![
        ProviderMenuItem::Section("OpenAI".to_string()),
        ProviderMenuItem::Model(test_provider_option("openai", "OpenAI", "gpt-5.5")),
        ProviderMenuItem::Section("Anthropic".to_string()),
        ProviderMenuItem::Model(test_provider_option(
            "anthropic",
            "Anthropic",
            "claude-opus-4.1",
        )),
    ];

    let filtered = filter_provider_menu_items(&items, "opus");

    assert_eq!(filtered.len(), 2);
    assert!(matches!(
        &filtered[0],
        ProviderMenuItem::Section(label) if label == "Anthropic"
    ));
    assert!(matches!(
        &filtered[1],
        ProviderMenuItem::Model(option) if option.provider_id == "anthropic"
    ));
}

#[test]
fn provider_menu_filter_moves_best_matching_provider_group_to_top() {
    let items = vec![
        ProviderMenuItem::Section("OpenAI".to_string()),
        ProviderMenuItem::Model(test_provider_option("openai", "OpenAI", "gpt-5.5")),
        ProviderMenuItem::Section("Codex".to_string()),
        ProviderMenuItem::Model(test_provider_option("codex", "Codex", "codex-pro")),
    ];

    let filtered = filter_provider_menu_items(&items, "codex");

    assert!(matches!(
        &filtered[0],
        ProviderMenuItem::Section(label) if label == "Codex"
    ));
    assert!(matches!(
        &filtered[1],
        ProviderMenuItem::Model(option) if option.provider_id == "codex"
    ));
}

#[test]
fn provider_menu_styles_unconfigured_providers_as_disabled() {
    let theme = Theme::for_dark_background(true);
    let provider = ProviderMenuItem::Provider(ProviderChoice {
        provider_id: "opencode".to_string(),
        name: "OpenCode".to_string(),
        description: None,
        auth_type: ProviderAuthType::ApiKey,
        authenticated: false,
        auth_detail: None,
        default_model: Some("gpt-5.5".to_string()),
        recommended: false,
    });
    let mut model = test_provider_option("opencode", "OpenCode", "gpt-5.5");
    model.provider_authenticated = false;
    let model = ProviderMenuItem::Model(model);

    assert_eq!(
        provider_menu_item_label_style(&provider, theme),
        theme.subtle()
    );
    assert_eq!(
        provider_menu_item_label_style(&model, theme),
        theme.subtle()
    );
}

#[test]
fn opening_reasoning_submenu_resets_list_scroll_offset() {
    let mut app = test_app();
    let mut option = test_provider_option("openai", "OpenAI", "gpt-5.5");
    option.default_reasoning = Some("high".to_string());
    option.reasoning_options = vec![
        ReasoningEffortDescriptor {
            effort: "low".to_string(),
            description: "low".to_string(),
        },
        ReasoningEffortDescriptor {
            effort: "high".to_string(),
            description: "high".to_string(),
        },
    ];
    app.provider_state.select(Some(12));
    *app.provider_state.offset_mut() = 10;

    app.open_reasoning_submenu(option);

    assert!(app.show_provider_popup);
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Reasoning);
    assert_eq!(app.provider_state.selected(), Some(1));
    assert_eq!(app.provider_state.offset(), 0);
}
