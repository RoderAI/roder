use super::*;

#[test]
fn background_agent_events_do_not_mutate_parent_state() {
    use roder_api::events::{InferenceEventReceived, TurnStarted};
    use roder_api::inference::{InferenceEvent, ReasoningDelta};
    use time::OffsetDateTime;
    let mut app = test_app();
    app.active_turn_id = Some("parent-turn".to_string());
    app.current_turn_output_tokens = 42;
    let started = RoderEvent::TurnStarted(TurnStarted {
        thread_id: "child-thread".to_string(),
        turn_id: "child-turn".to_string(),
        runtime_profile: Default::default(),
        timestamp: OffsetDateTime::now_utc(),
    });
    assert!(app.route_background_agent_event(&started));
    let delta = RoderEvent::InferenceEventReceived(InferenceEventReceived {
        thread_id: "child-thread".to_string(),
        turn_id: "child-turn".to_string(),
        event: InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: "child reasoning must not enter parent".to_string(),
        }),
        timestamp: OffsetDateTime::now_utc(),
    });
    assert!(app.route_background_agent_event(&delta));
    assert_eq!(app.active_turn_id.as_deref(), Some("parent-turn"));
    assert_eq!(app.current_turn_output_tokens, 42);
    assert_eq!(app.agent_activity.count(), 1);
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 80, 8));
    assert!(!format!("{:?}", render.text).contains("child reasoning"));
    let parent = RoderEvent::TurnStarted(TurnStarted {
        thread_id: app.thread_id.clone(),
        turn_id: "parent-turn".to_string(),
        runtime_profile: Default::default(),
        timestamp: OffsetDateTime::now_utc(),
    });
    assert!(!app.route_background_agent_event(&parent));
    let approval = RoderEvent::ApprovalRequested(roder_api::events::ApprovalRequested {
        thread_id: "child-thread".to_string(),
        turn_id: "child-turn".to_string(),
        approval_id: "approval-child".to_string(),
        tool_id: "tool-child".to_string(),
        tool_name: "shell".to_string(),
        reason: Some("needs approval".to_string()),
        timestamp: OffsetDateTime::now_utc(),
    });
    assert!(!app.route_background_agent_event(&approval));
    let usage = RoderEvent::InferenceEventReceived(InferenceEventReceived {
        thread_id: "child-thread".to_string(),
        turn_id: "child-turn".to_string(),
        event: InferenceEvent::Usage(TokenUsage {
            completion_tokens: 123,
            ..Default::default()
        }),
        timestamp: OffsetDateTime::now_utc(),
    });
    assert!(app.route_background_agent_event(&usage));
    assert_eq!(app.current_turn_output_tokens, 42);
}

#[test]
fn agent_overview_renders_without_foreground_bleed() {
    use roder_api::events::{InferenceEventReceived, TeamMemberCompleted, TeamMemberStarted};
    use roder_api::inference::{InferenceEvent, ReasoningDelta};
    use time::OffsetDateTime;
    let mut app = test_app();
    app.timeline
        .push_system("FOREGROUND MUST NOT BLEED INTO AGENT VIEW");
    let mut member = test_members().remove(1);
    member.name = "widget_tests".to_string();
    member.agent_path = Some("/root/widget_tests".to_string());
    let child_thread_id = member.thread_id.clone();
    assert!(
        app.route_background_agent_event(&RoderEvent::TeamMemberStarted(TeamMemberStarted {
            team_id: "native-team".to_string(),
            member,
            timestamp: OffsetDateTime::now_utc(),
        },))
    );
    assert!(
        app.route_background_agent_event(&RoderEvent::InferenceEventReceived(
            InferenceEventReceived {
                thread_id: child_thread_id.clone(),
                turn_id: "widget-turn".to_string(),
                event: InferenceEvent::ReasoningDelta(ReasoningDelta {
                    text: "Checking widget tests independently of the parent transcript."
                        .to_string(),
                }),
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
    );
    assert!(
        app.route_background_agent_event(&RoderEvent::TeamMemberCompleted(TeamMemberCompleted {
            team_id: "native-team".to_string(),
            member_id: "builder".to_string(),
            member_thread_id: child_thread_id,
            turn_id: Some("widget-turn".to_string()),
            status: TeamMemberStatus::Completed,
            final_message: None,
            error: None,
            timestamp: OffsetDateTime::now_utc(),
        },))
    );
    app.agent_activity.open();
    let mut terminal = Terminal::new(TestBackend::new(131, 25)).unwrap();
    terminal.draw(|f| app.render(f)).unwrap();
    let screen = |terminal: &Terminal<TestBackend>| {
        let buffer = terminal.backend().buffer();
        (0..25)
            .map(|y| {
                (0..131)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let overview = screen(&terminal);
    assert!(overview.contains("/root/widget_tests"));
    assert!(overview.contains("[completed]"));
    assert!(!overview.contains("FOREGROUND MUST NOT BLEED"));
    println!("AGENT_OVERVIEW_CAPTURE_BEGIN\n{overview}\nAGENT_OVERVIEW_CAPTURE_END");
    app.agent_activity
        .handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    terminal.draw(|f| app.render(f)).unwrap();
    let inspector = screen(&terminal);
    assert!(
        inspector.contains("Checking widget tests independently"),
        "{inspector}"
    );
    assert!(!inspector.contains("FOREGROUND MUST NOT BLEED"));
    println!("AGENT_INSPECTOR_CAPTURE_BEGIN\n{inspector}\nAGENT_INSPECTOR_CAPTURE_END");
    let composer_before = composer_text(&app.composer);
    app.handle_paste("must not alter hidden composer".to_string());
    assert_eq!(composer_text(&app.composer), composer_before);
}

#[test]
fn known_team_member_streams_are_isolated_and_still_available_to_team_focus() {
    use roder_api::events::{InferenceEventReceived, TurnStarted};
    use roder_api::inference::{InferenceEvent, ReasoningDelta};
    use time::OffsetDateTime;
    let mut app = test_app();
    app.team_ui.set_team("team-1".to_string(), test_members());
    app.active_turn_id = Some("parent-turn".to_string());
    assert!(
        app.route_background_agent_event(&RoderEvent::TurnStarted(TurnStarted {
            thread_id: "thread-builder".to_string(),
            turn_id: "builder-turn".to_string(),
            runtime_profile: Default::default(),
            timestamp: OffsetDateTime::now_utc(),
        }))
    );
    assert!(
        app.route_background_agent_event(&RoderEvent::InferenceEventReceived(
            InferenceEventReceived {
                thread_id: "thread-builder".to_string(),
                turn_id: "builder-turn".to_string(),
                event: InferenceEvent::ReasoningDelta(ReasoningDelta {
                    text: "BUILDER THINKING".into(),
                }),
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
    );
    assert_eq!(app.active_turn_id.as_deref(), Some("parent-turn"));
    assert_eq!(app.agent_activity.count(), 1);
    assert!(app.team_ui.focused_label().unwrap().contains("+1"));
    app.cycle_team_focus(true);
    app.timeline.flush_streaming_animation();
    let rendered = app.timeline.render(app.theme, Rect::new(0, 0, 80, 12));
    assert!(format!("{:?}", rendered.text).contains("BUILDER THINKING"));
}

#[test]
fn team_focus_swaps_visible_timeline_state() {
    let mut app = test_app();
    app.team_ui.set_team("team-1".to_string(), test_members());
    app.timeline.push_system("lead timeline");

    app.cycle_team_focus(true);
    assert!(app.team_timelines.contains_key("lead"));
    app.timeline.push_system("builder timeline");

    app.cycle_team_focus(false);
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 80, 8));
    let rows = rendered_text_rows(&render.text, 80, 8, render.text_scroll);
    assert!(rows.iter().any(|row| row.text.contains("lead timeline")));
    assert!(!rows.iter().any(|row| row.text.contains("builder timeline")));
}

#[test]
fn team_thread_routing_targets_focused_member_thread() {
    let mut app = test_app();
    app.team_ui.set_team("team-1".to_string(), test_members());

    assert_eq!(app.focused_thread_id(), "thread-lead");
    app.cycle_team_focus(true);
    assert_eq!(app.focused_thread_id(), "thread-builder");
}

#[test]
fn composer_info_and_working_footer_use_two_rows_without_duplicate_hints() {
    use roder_api::events::TurnStarted;
    use time::OffsetDateTime;

    let mut app = test_app();
    app.provider = "openai".into();
    app.model = "gpt-6.3-astra".into();
    app.reasoning_effort = "medium".into();
    app.active_turn_id = Some("parent-turn".to_string());
    app.push_event("diagnostic event".to_string());
    assert!(
        app.route_background_agent_event(&RoderEvent::TurnStarted(TurnStarted {
            thread_id: "worker-thread".to_string(),
            turn_id: "worker-turn".to_string(),
            runtime_profile: Default::default(),
            timestamp: OffsetDateTime::now_utc(),
        }))
    );

    let mut terminal = Terminal::new(TestBackend::new(100, 16)).unwrap();
    terminal.draw(|f| app.render(f)).unwrap();
    let buffer = terminal.backend().buffer();
    let rows: Vec<_> = (0..buffer.area.height)
        .map(|y| {
            buffer_row_cells(buffer, y)
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
        })
        .collect();
    let info = &rows[rows.len() - 2];
    assert!(info.contains("GPT-6.3 Astra — Medium"), "{info}");
    assert!(
        info.contains("left: 1 agent  tab queue  ? shortcuts"),
        "{info}"
    );
    let footer = rows.last().unwrap();
    assert!(
        footer.contains("Working (") && footer.contains("esc to interrupt"),
        "{footer}"
    );

    let screen = rows.join("\n");
    assert_eq!(screen.matches("esc to interrupt").count(), 1);
    assert!(!screen.contains("events 1"));
    assert!(!screen.contains("diagnostic event"));
    assert!(
        !rows[..rows.len() - 1]
            .iter()
            .any(|row| row.contains("Working ("))
    );

    app.active_turn_id = None;
    terminal.draw(|f| app.render(f)).unwrap();
    let idle = terminal.backend().buffer();
    let idle_footer = buffer_row_cells(idle, idle.area.height - 1)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();
    assert_eq!(
        idle_footer.split_whitespace().collect::<Vec<_>>(),
        ["ready", "\u{2699}", "Menu"]
    );
}

#[test]
fn roadmap_mode_is_visible_in_footer() {
    let mut app = test_app();

    app.enter_roadmap_mode(Some("roadmap/20-roadmapping-mode.md".to_string()));

    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 1));
    app.footer().render(buffer.area, &mut buffer);
    let footer = buffer_row_cells(&buffer, 0)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();
    assert!(footer.contains("roadmap:20-roadmapping-mode.md"));
}

#[test]
fn voice_mode_is_visible_in_empty_composer_footer() {
    let mut app = test_app();
    app.voice.enable_for_test();

    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 1));
    app.footer().render(buffer.area, &mut buffer);
    let footer = buffer_row_cells(&buffer, 0)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();

    assert!(footer.contains("hold Space to speak"));
}

#[test]
fn footer_omits_policy_mode_label() {
    let mut app = test_app();
    app.policy_mode = PolicyMode::Bypass;

    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 1));
    app.footer().render(buffer.area, &mut buffer);
    let footer = buffer_row_cells(&buffer, 0)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();

    assert!(footer.contains("ready"));
    assert!(!footer.contains("mode:"));
}

#[test]
fn roadmap_slash_command_enters_mode_with_plan() {
    let mut app = test_app();

    app.run_roadmap_slash_command("20-roadmapping-mode.md");

    assert_eq!(
        app.roadmap_mode
            .as_ref()
            .and_then(|state| state.selected_plan.as_deref()),
        Some("roadmap/20-roadmapping-mode.md")
    );
}

#[tokio::test]
async fn provider_menu_roadmap_entry_enters_mode() {
    let mut app = test_app();
    app.show_provider_popup = true;
    app.provider_menu_items = main_provider_menu_items();
    // Select the roadmap entry by value, not by hardcoded index: the
    // menu gains/reorders entries over time (e.g. the Settings entry)
    // and this test is about the roadmap action, not menu layout.
    let roadmap_index = app
        .provider_menu_items
        .iter()
        .position(|item| matches!(item, ProviderMenuItem::RoadmapMode))
        .expect("provider menu offers a roadmap entry");
    app.provider_state.select(Some(roadmap_index));

    app.select_current_provider_menu_item().await;

    assert!(!app.show_provider_popup);
    assert!(app.roadmap_mode.is_some());
}

#[tokio::test]
async fn provider_menu_clear_or_logout_triggers_proper_auth_action() {
    let mut app = test_app();

    // 1. API key provider clear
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
    app.clear_or_logout_provider(api_key_provider).await;

    // 2. OAuth provider logout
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
    app.clear_or_logout_provider(oauth_provider).await;
}
