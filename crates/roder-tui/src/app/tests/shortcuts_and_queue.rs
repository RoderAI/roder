use super::*;

#[tokio::test]
async fn selecting_model_with_reasoning_opens_reasoning_submenu() {
    let mut app = test_app();
    app.show_provider_popup = true;
    let mut option = test_provider_option("cursor", "Cursor", "gpt-5.5");
    option.reasoning_options = vec![ReasoningEffortDescriptor {
        effort: "high".to_string(),
        description: "high".to_string(),
    }];

    app.select_provider_model(option).await;

    assert!(app.show_provider_popup);
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Reasoning);
    assert_eq!(app.provider_menu_items.len(), 2);
    assert!(matches!(
        &app.provider_menu_items[0],
        ProviderMenuItem::Reasoning(choice) if choice.effort == "high"
    ));
}

#[test]
fn thinking_menu_includes_max_when_model_advertises_it() {
    let mut app = test_app();
    let mut option = test_provider_option("codex", "Codex", "gpt-5.6-sol");
    option.default_reasoning = Some("low".to_string());
    option.reasoning_options = vec![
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
    ];

    app.open_reasoning_submenu(option);

    let efforts: Vec<_> = app
        .provider_menu_items
        .iter()
        .filter_map(|item| match item {
            ProviderMenuItem::Reasoning(choice) => Some(choice.effort.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        efforts.contains(&"max"),
        "Ctrl+P thinking menu must list max when advertised; got {efforts:?}"
    );
    assert!(
        efforts.contains(&"ultra"),
        "Ctrl+P thinking menu must list ultra when advertised; got {efforts:?}"
    );
    let labels: Vec<_> = app
        .provider_menu_items
        .iter()
        .filter_map(|item| match item {
            ProviderMenuItem::Reasoning(choice) => {
                Some(format!("{} - {}", choice.effort, choice.description))
            }
            _ => None,
        })
        .collect();
    assert!(
        labels.iter().any(|label| label.starts_with("max -")),
        "max should render as a selectable thinking-menu row; got {labels:?}"
    );
}

#[test]
fn provider_choice_label_prompts_for_missing_api_key() {
    let provider = ProviderChoice {
        provider_id: "opencode".to_string(),
        name: "OpenCode".to_string(),
        description: None,
        auth_type: ProviderAuthType::ApiKey,
        authenticated: false,
        auth_detail: None,
        default_model: Some("gpt-5.5".to_string()),
        recommended: false,
    };

    assert_eq!(provider.label(), "OpenCode - paste API key");
}

#[test]
fn provider_api_key_prompt_hides_pasted_key() {
    let theme = Theme::for_dark_background(true);
    let empty = api_key_input_line("", false, theme);
    assert_eq!(empty.spans[1].content, "paste API key");

    let pasted = api_key_input_line("sk-secret", true, theme);
    assert_eq!(pasted.spans[1].content, "[api key hidden]");
    assert!(!pasted.to_string().contains("secret"));
}

#[test]
fn api_key_pages_belong_to_the_provider_and_every_search_provider_has_one() {
    assert_eq!(
        provider_api_key_url("cursor"),
        Some("https://cursor.com/dashboard/integrations")
    );
    assert_eq!(
        provider_api_key_url("anthropic"),
        Some("https://platform.claude.com/settings/keys")
    );
    // A custom provider must not be sent to some other vendor's site.
    assert_eq!(provider_api_key_url("my-local-llm"), None);
    for provider in roder_config::WEB_SEARCH_PROVIDERS {
        let url = web_search_api_key_url(provider);
        assert!(
            url.is_some_and(|url| url.starts_with("https://")),
            "{provider}"
        );
    }
}

#[test]
fn provider_menu_navigation_skips_section_headers() {
    let mut app = test_app();
    app.provider_menu_items = vec![
        ProviderMenuItem::Section("Codex".to_string()),
        ProviderMenuItem::Model(test_provider_option("codex", "Codex", "gpt-5.5")),
        ProviderMenuItem::Back,
    ];
    app.provider_state.select(Some(1));

    app.select_previous_provider_menu_item();
    assert_eq!(app.provider_state.selected(), Some(2));

    app.select_next_provider_menu_item();
    assert_eq!(app.provider_state.selected(), Some(1));
}

#[test]
fn provider_search_line_shows_placeholder_and_query() {
    let theme = Theme::for_dark_background(true);
    let placeholder = provider_search_line("", theme);
    assert_eq!(placeholder.spans[1].content, "type to filter");

    let query = provider_search_line("codex", theme);
    assert_eq!(query.spans[1].content, "codex");
}

#[test]
fn spinner_menu_items_include_all_spinners_and_back() {
    let mut items = WorkingSpinner::all()
        .iter()
        .copied()
        .map(ProviderMenuItem::Spinner)
        .chain(std::iter::once(ProviderMenuItem::Back))
        .collect::<Vec<_>>();

    assert_eq!(items.len(), WorkingSpinner::all().len() + 1);
    assert!(matches!(items.pop(), Some(ProviderMenuItem::Back)));
}

#[test]
fn shell_command_requires_non_empty_bang_prefix() {
    assert_eq!(
        shell_command_from_input("!echo hi").as_deref(),
        Some("echo hi")
    );
    assert_eq!(
        shell_command_from_input("!  echo hi  ").as_deref(),
        Some("echo hi")
    );
    assert_eq!(shell_command_from_input("!"), None);
    assert_eq!(shell_command_from_input("echo hi"), None);
}

#[test]
fn composer_mode_tracks_shell_prefix() {
    assert_eq!(
        composer::composer_mode_from_text("!echo hi"),
        composer::ComposerMode::Shell
    );
    assert_eq!(
        composer::composer_mode_from_text("echo hi"),
        composer::ComposerMode::Chat
    );
}

#[test]
fn active_turn_prompt_shortcuts_queue_tab_only() {
    // Tab queues a prompt while a turn is running.
    assert_eq!(
        active_turn_prompt_shortcut(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), true),
        Some(ActiveTurnPromptShortcut::Queue)
    );
    // Enter steers (not queues), so it is no longer a queue shortcut here.
    assert_eq!(
        active_turn_prompt_shortcut(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), true),
        None
    );
}

#[test]
fn active_turn_prompt_shortcuts_do_not_steal_empty_or_modified_keys() {
    assert_eq!(
        active_turn_prompt_shortcut(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), false),
        None
    );
    assert_eq!(
        active_turn_prompt_shortcut(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT), true),
        None
    );
    assert_eq!(
        active_turn_prompt_shortcut(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL), true),
        None
    );
}

#[test]
fn composer_tab_queues_only_when_prompt_is_prepared() {
    assert!(composer_queue_key(
        KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        true
    ));
    assert!(!composer_queue_key(
        KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        false
    ));
    assert!(!composer_queue_key(
        KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT),
        true
    ));
}

#[test]
fn queued_prompt_shortcut_starts_when_idle_and_queues_when_busy() {
    let mut app = test_app();
    assert!(!app.should_queue_prepared_prompt());

    app.active_turn_id = Some("turn-test".to_string());
    assert!(app.should_queue_prepared_prompt());
}

#[test]
fn queued_prompt_buttons_create_actions_for_visible_rows() {
    let buttons = queued_prompt_buttons(Rect::new(10, 20, 100, 5), 2);

    let actions: Vec<_> = buttons[..5].iter().map(|button| button.action).collect();
    assert_eq!(
        actions,
        [
            QueuedPromptAction::MoveUp,
            QueuedPromptAction::MoveDown,
            QueuedPromptAction::Edit,
            QueuedPromptAction::Steer,
            QueuedPromptAction::Delete,
        ]
    );
    assert!(
        buttons[..5]
            .windows(2)
            .all(|pair| pair[0].area.right() <= pair[1].area.x)
    );
    assert_eq!(buttons.len(), 10);
    assert_eq!(buttons[0].index, 0);
    assert_eq!(buttons[5].index, 1);
    assert_eq!(buttons[5].area.y, 22);
}

#[test]
fn provider_auth_messages_reflect_status() {
    let signed_in = ProviderAuthResult {
        signed_in: true,
        account_id: Some("acct".to_string()),
    };
    assert_eq!(
        provider_auth_message(
            "Codex",
            "auth/codex/logout",
            "auth/codex/status",
            &signed_in
        ),
        "system: signed in with Codex account acct."
    );

    let signed_out = ProviderAuthResult {
        signed_in: false,
        account_id: None,
    };
    assert_eq!(
        provider_auth_message(
            "Grok Build",
            "auth/supergrok/logout",
            "auth/supergrok/status",
            &signed_out
        ),
        "system: signed out of Grok Build."
    );
    assert_eq!(
        provider_auth_message(
            "Codex",
            "auth/codex/logout",
            "auth/codex/logout",
            &signed_in
        ),
        "system: signed out of Codex."
    );
}
