use super::*;

#[test]
fn provider_popup_header_displays_correct_action_for_selected_provider() {
    let mut app = test_app();
    app.show_provider_popup = true;
    app.provider_popup_screen = ProviderPopupScreen::Providers;

    // 1. Unauthenticated provider selected -> reset
    let unauth_provider = ProviderChoice {
        provider_id: "google".to_string(),
        name: "Google".to_string(),
        description: None,
        auth_type: ProviderAuthType::ApiKey,
        authenticated: false,
        auth_detail: None,
        default_model: None,
        recommended: false,
    };
    app.provider_menu_items = vec![ProviderMenuItem::Provider(unauth_provider)];
    app.provider_state.select(Some(0));
    let title = app.provider_popup_title();
    assert!(title.contains("Delete reset"));

    // 2. Authenticated API key provider selected -> clear
    let api_key_provider = ProviderChoice {
        provider_id: "google".to_string(),
        name: "Google".to_string(),
        description: None,
        auth_type: ProviderAuthType::ApiKey,
        authenticated: true,
        auth_detail: Some("configured".to_string()),
        default_model: None,
        recommended: false,
    };
    app.provider_menu_items = vec![ProviderMenuItem::Provider(api_key_provider)];
    app.provider_state.select(Some(0));
    let title = app.provider_popup_title();
    assert!(title.contains("Delete clear"));

    // 3. Authenticated OAuth provider selected -> sign out
    let oauth_provider = ProviderChoice {
        provider_id: "codex".to_string(),
        name: "Codex".to_string(),
        description: None,
        auth_type: ProviderAuthType::OAuth,
        authenticated: true,
        auth_detail: Some("signed in".to_string()),
        default_model: None,
        recommended: true,
    };
    app.provider_menu_items = vec![ProviderMenuItem::Provider(oauth_provider)];
    app.provider_state.select(Some(0));
    let title = app.provider_popup_title();
    assert!(title.contains("Delete sign out"));
}

#[test]
fn roadmap_prompt_submission_adds_context() {
    let mut app = test_app();
    app.enter_roadmap_mode(Some("roadmap/20-roadmapping-mode.md".to_string()));
    app.composer.insert_str("continue the selected task");

    let pending = app.take_prepared_prompt().unwrap();

    assert_eq!(pending.display, "continue the selected task");
    assert!(pending.message.contains("Roadmapping mode is active"));
    assert!(pending.message.contains("Selected roadmap:"));
    assert!(pending.message.contains("continue the selected task"));
}

#[test]
fn roadmap_attached_thread_becomes_prompt_target() {
    let mut app = test_app();
    app.enter_roadmap_mode(Some("roadmap/20-roadmapping-mode.md".to_string()));
    app.roadmap_mode
        .as_mut()
        .unwrap()
        .attach_thread("thread-roadmap");

    assert_eq!(app.focused_thread_id(), "thread-roadmap");
}

#[test]
fn roadmap_document_keeps_activity_as_secondary_evidence() {
    let mut app = test_app();
    app.enter_roadmap_mode(Some("roadmap/20-roadmapping-mode.md".to_string()));
    app.timeline.push_system("worker evidence");

    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 80));
    app.roadmap_document(buffer.area)
        .render(buffer.area, &mut buffer);
    let rows = (0..buffer.area.height)
        .map(|row| {
            buffer_row_cells(&buffer, row)
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rows.contains("Roadmap"));
    assert!(rows.contains("Activity Evidence"));
    assert!(rows.contains("worker evidence"));
}

#[test]
fn roadmap_mode_uses_custom_workspace_instead_of_chat_frame() {
    let mut app = test_app();
    app.enter_roadmap_mode(Some("roadmap/20-roadmapping-mode.md".to_string()));

    let backend = TestBackend::new(120, 36);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| app.render(f)).unwrap();
    let buffer = terminal.backend().buffer();
    let rows = (0..buffer.area.height)
        .map(|row| {
            buffer_row_cells(buffer, row)
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    assert!(rows.contains("Roadmap"));
    assert!(rows.contains("Tasks"));
    assert!(rows.contains("Workers"));
    assert!(rows.contains("Validation"));
    assert!(!rows.contains("Send"));
}

#[tokio::test]
async fn roadmap_workspace_keys_manage_tasks_and_leave_mode() {
    let mut app = test_app();
    let workspace = temp_roadmap_workspace();
    std::fs::write(
        workspace.join("roadmap/20-roadmapping-mode.md"),
        "# Roadmapping Mode Implementation Plan\n\n**Goal:** Add roadmapping mode.\n**Architecture:** Roadmap documents are first-class state.\n**Tech Stack:** Rust.\n\n## Owned Paths\n\n- Modify: `crates/roder-tui/src/roadmap.rs`\n\n## Tasks\n\n- [ ] Add roadmap tests\n- [ ] Wire roadmap keys\n\nRun:\n\n```sh\ncargo test -p roder-tui roadmap\n```\n\nAcceptance:\n- Roadmap mode renders.\n\n## Phase Acceptance\n\n- [ ] TUI works.\n",
    )
    .unwrap();
    std::fs::write(
        workspace.join("roadmap/21-second-plan.md"),
        "# Second Plan\n\n**Goal:** Exercise plan focus.\n**Architecture:** Roadmap documents are first-class state.\n**Tech Stack:** Rust.\n\n## Owned Paths\n\n- Modify: `crates/roder-tui/src/app.rs`\n\n## Tasks\n\n- [ ] Second plan task\n\nRun:\n\n```sh\ncargo test -p roder-tui roadmap\n```\n\nAcceptance:\n- Plan navigation works.\n\n## Phase Acceptance\n\n- [ ] TUI works.\n",
    )
    .unwrap();
    app.roadmap_mode = Some(
        RoadmapModeState::load(&workspace, Some("20-roadmapping-mode.md".to_string())).unwrap(),
    );

    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.focused_task_id.as_deref()),
        Some("task-add-roadmap-tests")
    );
    assert_eq!(
        app.roadmap_mode.as_ref().map(|state| state.focused_pane),
        Some(crate::roadmap::RoadmapPaneFocus::Tasks)
    );

    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode.as_ref().map(|state| state.focused_pane),
        Some(crate::roadmap::RoadmapPaneFocus::TaskDetail)
    );

    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
            .await
    );
    assert_eq!(
        app.roadmap_mode.as_ref().map(|state| state.focused_pane),
        Some(crate::roadmap::RoadmapPaneFocus::Tasks)
    );

    app.roadmap_mode.as_mut().unwrap().focused_pane = crate::roadmap::RoadmapPaneFocus::Plans;
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.selected_plan.as_deref()),
        Some("roadmap/21-second-plan.md")
    );
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.selected_plan.as_deref()),
        Some("roadmap/20-roadmapping-mode.md")
    );

    app.roadmap_mode.as_mut().unwrap().focused_pane = crate::roadmap::RoadmapPaneFocus::Tasks;
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.focused_task_id.as_deref()),
        Some("task-wire-roadmap-keys")
    );

    app.roadmap_mode.as_mut().unwrap().attach_thread("thread-a");
    app.roadmap_mode.as_mut().unwrap().attach_thread("thread-b");
    app.roadmap_mode.as_mut().unwrap().focused_pane = crate::roadmap::RoadmapPaneFocus::Agents;
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.selected_thread_id.as_deref()),
        Some("thread-a")
    );
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.selected_thread_id.as_deref()),
        Some("thread-b")
    );

    app.roadmap_mode.as_mut().unwrap().focused_pane = crate::roadmap::RoadmapPaneFocus::Activity;
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode.as_ref().map(|state| state.activity_scroll),
        Some(1)
    );
    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .await
    );
    assert_eq!(
        app.roadmap_mode.as_ref().map(|state| state.activity_scroll),
        Some(0)
    );

    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE))
            .await
    );
    assert!(
        app.roadmap_mode
            .as_ref()
            .is_some_and(|state| state.validation_diagnostics.is_empty())
    );

    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            .await
    );
    assert!(app.roadmap_mode.is_none(), "events: {:?}", app.events);
}

#[tokio::test]
async fn roadmap_worker_enter_loads_worker_chat_view() {
    let mut app = test_app();
    let worker = start_test_thread(&app).await;
    app.roadmap_mode = Some(RoadmapModeState::new(Some(
        "roadmap/20-roadmapping-mode.md".to_string(),
    )));
    let roadmap = app.roadmap_mode.as_mut().unwrap();
    roadmap.focused_pane = crate::roadmap::RoadmapPaneFocus::Agents;
    roadmap.attach_thread(worker.thread.id.clone());

    assert!(
        app.handle_roadmap_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await
    );

    assert!(app.roadmap_mode.is_none());
    assert_eq!(app.thread_id, worker.thread.id);
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    let rows = rendered_text_rows(&render.text, 100, 8, render.text_scroll);
    assert!(
        rows.iter()
            .any(|row| row.text.contains("monitoring roadmap worker"))
    );
}

#[test]
fn interrupt_params_target_focused_team_member() {
    let mut app = test_app();
    app.team_ui.set_team("team-1".to_string(), test_members());
    app.cycle_team_focus(true);

    let params = app.interrupt_params("turn-team".to_string());

    assert_eq!(params.thread_id, "thread-builder");
    assert_eq!(params.turn_id.as_deref(), Some("turn-team"));
}

#[test]
fn theme_primary_text_uses_terminal_default_for_contrast() {
    for dark in [true, false] {
        let theme = Theme::for_dark_background(dark);
        assert_eq!(theme.text, Color::Reset);
        assert_eq!(theme.text_strong, Color::Reset);
    }
}

#[test]
fn baseline_dialog_surface_uses_terminal_background() {
    for dark in [true, false] {
        let theme = Theme::for_dark_background(dark);
        assert_eq!(theme.body_background, None);
        assert_eq!(theme.dialog_bg, Color::Reset);
        assert_eq!(theme.dialog_shadow, Color::Reset);
        assert_eq!(theme.dialog_surface().bg, Some(Color::Reset));
    }
}

#[test]
fn commentary_theme_role_uses_white_on_dark_backgrounds() {
    assert_eq!(
        Theme::for_dark_background(true).commentary,
        Color::Indexed(15)
    );
    assert_eq!(
        Theme::for_dark_background(false).commentary,
        Color::Indexed(16)
    );
}

#[test]
fn user_message_background_has_ansi_fallback_and_truecolor_upgrade() {
    assert_eq!(
        Theme::for_terminal_capabilities(true, TerminalColorDepth::Ansi256).user_message_bg,
        Color::Indexed(236)
    );
    assert_eq!(
        Theme::for_terminal_capabilities(true, TerminalColorDepth::TrueColor).user_message_bg,
        Color::Rgb(0x2c, 0x2c, 0x2c)
    );
    assert_eq!(
        Theme::for_terminal_capabilities(false, TerminalColorDepth::Ansi256).user_message_bg,
        Color::Indexed(254)
    );
    assert_eq!(
        Theme::for_terminal_capabilities(false, TerminalColorDepth::TrueColor).user_message_bg,
        Color::Rgb(0xef, 0xef, 0xef)
    );
}

#[test]
fn tmux_truecolor_detection_accepts_rgb_or_tc_capabilities() {
    assert!(tmux_info_has_truecolor(" 199: RGB: (flag) true\n"));
    assert!(tmux_info_has_truecolor(" 227: Tc: (flag) true\n"));
    assert!(!tmux_info_has_truecolor(" 199: RGB: [missing]\n"));
    assert!(!tmux_info_has_truecolor(" 227: Tc: [missing]\n"));
}

#[test]
fn semantic_theme_roles_do_not_use_named_black_or_white() {
    for dark in [true, false] {
        let theme = Theme::for_dark_background(dark);
        let colors = [
            theme.text,
            theme.text_strong,
            theme.commentary,
            theme.muted,
            theme.subtle,
            theme.accent,
            theme.accent_soft,
            theme.tool,
            theme.tool_running,
            theme.working,
            theme.working_sheen,
            theme.diff_added,
            theme.diff_added_bg,
            theme.diff_removed,
            theme.diff_removed_bg,
            theme.diff_line_number,
            theme.shell,
            theme.error,
            theme.border,
            theme.mode_default,
            theme.mode_accept_all,
            theme.mode_plan,
            theme.mode_bypass,
            theme.dialog,
            theme.dialog_bg,
            theme.dialog_shadow,
            theme.dialog_key_bg,
            theme.selection_fg,
            theme.selection_bg,
        ];
        assert!(!colors.contains(&Color::White));
        assert!(!colors.contains(&Color::Black));
    }
}
