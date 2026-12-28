use super::*;

#[test]
fn context_window_breakdown_segments_conversation_from_prompt_remainder() {
    let theme = Theme::for_dark_background(true);
    let breakdown = ContextWindowBreakdown {
        system_tokens: 4_000,
        skills_tokens: 1_000,
        retrieved_tokens: 2_000,
        prompt_tokens: 20_000,
        output_tokens: 3_000,
        ..Default::default()
    };

    let segments = breakdown.segments(
        ContextWindowCounter {
            used_tokens: 23_000,
            max_tokens: 100_000,
            hovered: true,
        },
        theme,
    );
    let labels = segments
        .iter()
        .map(|segment| (segment.label, segment.tokens))
        .collect::<Vec<_>>();

    assert_eq!(
        labels,
        vec![
            ("System / context", 4_000),
            ("Skills", 1_000),
            ("Retrieved context", 2_000),
            ("Conversation", 13_000),
            ("Output", 3_000),
        ]
    );
}

#[test]
fn context_popup_rows_add_up_to_the_total() {
    let mut breakdown = ContextWindowBreakdown::default();
    breakdown.start_context_turn("turn".into());
    breakdown.skills_tokens = 6_000;
    breakdown
        .record_usage(&TokenUsage::new(281_000, 1_000, 282_000).with_cached_prompt_tokens(280_000));
    let counter = ContextWindowCounter {
        used_tokens: 282_000,
        max_tokens: 500_000,
        hovered: true,
    };
    let theme = Theme::for_dark_background(true);
    let total = breakdown
        .segments(counter, theme)
        .iter()
        .map(|segment| segment.tokens)
        .sum::<u64>();
    assert_eq!(total, 282_000);

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 16)).unwrap();
    terminal
        .draw(|f| render_context_window_popup(f, f.area(), counter, breakdown, theme))
        .unwrap();
    let text = terminal
        .backend()
        .buffer()
        .content
        .chunks(60)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>();
    let row = |label: &str| text.iter().position(|row| row.contains(label)).unwrap();
    // Cached input is part of the rows above, so it is set apart from them.
    assert!(
        row("Includes from cache") > row("Available") + 1,
        "{text:#?}"
    );
}

#[test]
fn context_window_popup_area_sits_top_right_and_clamps() {
    assert_eq!(
        context_window_popup_area(Rect::new(0, 0, 120, 40)),
        Some(Rect::new(66, 0, 54, 14))
    );
    assert_eq!(
        context_window_popup_area(Rect::new(5, 2, 30, 8)),
        Some(Rect::new(5, 2, 30, 8))
    );
    assert_eq!(context_window_popup_area(Rect::new(0, 0, 20, 8)), None);
}

#[test]
fn context_block_categories_map_cursor_like_sources() {
    assert_eq!(
        context_block_category("Instruction"),
        ContextBreakdownCategory::System
    );
    assert_eq!(
        context_block_category("RetrievedDocument"),
        ContextBreakdownCategory::Retrieved
    );
    assert_eq!(
        context_block_category("skill:index"),
        ContextBreakdownCategory::Skills
    );
    assert_eq!(
        context_block_category("ToolAvailability"),
        ContextBreakdownCategory::OtherContext
    );
}

#[test]
fn working_elapsed_formats_like_status_text() {
    assert_eq!(format_working_elapsed(Duration::from_secs(9)), "9s");
    assert_eq!(format_working_elapsed(Duration::from_secs(175)), "2m 55s");
    assert_eq!(
        format_working_elapsed(Duration::from_secs(3_725)),
        "1h 2m 5s"
    );
}

#[test]
fn spinner_frame_cycles_configured_frames() {
    assert_eq!(spinner_frame(WorkingSpinner::Line, 0), "-");
    assert_eq!(spinner_frame(WorkingSpinner::Line, 1), "\\");
    assert_eq!(spinner_frame(WorkingSpinner::Line, 4), "-");
}

#[test]
fn padded_spinner_frames_keep_status_width_stable() {
    for spinner in WorkingSpinner::all() {
        let width = spinner_frame_width(*spinner);
        for frame in 0..16 {
            assert_eq!(padded_spinner_frame(*spinner, frame).chars().count(), width);
        }
    }
}

#[test]
fn top_status_animation_interval_is_locked_to_calm_6fps() {
    assert_eq!(TOP_STATUS_ANIMATION_FPS, 6);
    assert_eq!(
        top_status_animation_interval(),
        Duration::from_nanos(166_666_666)
    );
}

#[test]
fn top_status_animation_advances_at_most_one_frame_per_tick() {
    let start = Instant::now();
    let mut next_tick = start + top_status_animation_interval();
    let mut frame = 10;

    advance_top_status_animation(&mut frame, &mut next_tick, start);
    assert_eq!(frame, 10);
    assert_eq!(
        top_status_animation_poll_timeout(next_tick, start),
        top_status_animation_interval()
    );

    let delayed = start + Duration::from_secs(1);
    advance_top_status_animation(&mut frame, &mut next_tick, delayed);
    assert_eq!(frame, 11);
    assert_eq!(next_tick, delayed + top_status_animation_interval());
}

#[test]
fn working_spinner_parses_config_ids() {
    assert_eq!(
        WorkingSpinner::from_config(Some("line")),
        WorkingSpinner::Line
    );
    assert_eq!(
        WorkingSpinner::from_config(Some("unknown")),
        WorkingSpinner::Dots
    );
    assert_eq!(WorkingSpinner::from_config(None), WorkingSpinner::Dots);
}

#[test]
fn scroll_acceleration_is_enabled_by_default() {
    assert!(
        TuiUserConfig::default()
            .scroll_settings()
            .acceleration_enabled
    );
}

#[test]
fn scroll_acceleration_can_be_disabled_in_config() {
    let config = TuiUserConfig {
        scroll_acceleration: Some(TuiScrollAccelerationConfig {
            enabled: Some(false),
        }),
        ..TuiUserConfig::default()
    };

    assert!(!config.scroll_settings().acceleration_enabled);
}

#[test]
fn scroll_speed_config_sets_base_rows() {
    let config = TuiUserConfig {
        scroll_speed: Some(4.5),
        ..TuiUserConfig::default()
    };

    assert_eq!(config.scroll_settings().fixed_rows_per_tick, 4.5);
}

#[test]
fn smooth_scrolling_is_on_unless_disabled() {
    assert!(TuiUserConfig::default().scroll_settings().smooth);
    let config = TuiUserConfig {
        smooth_scroll: Some(false),
        ..TuiUserConfig::default()
    };
    assert!(!config.scroll_settings().smooth);
}

#[test]
fn message_folding_is_disabled_by_default() {
    assert!(!TuiUserConfig::default().timeline_settings().message_folding);
}

#[test]
fn message_folding_can_be_enabled_in_config() {
    let config = TuiUserConfig {
        timeline: Some(TuiTimelineConfig {
            message_folding: Some(true),
        }),
        ..TuiUserConfig::default()
    };

    assert!(config.timeline_settings().message_folding);
}

#[test]
fn tui_config_path_targets_home_roder_config() {
    let rendered = tui_config_path().to_string_lossy().replace('\\', "/");
    assert!(rendered.ends_with("/.roder/config.toml"));
    assert!(!rendered.ends_with("/w/.roder/config.toml"));
}

#[test]
fn top_layout_starts_with_header_and_transcript() {
    assert_eq!(
        top_layout_constraints(),
        [Constraint::Length(1), Constraint::Min(5)]
    );
}

#[test]
fn event_log_height_only_allocates_space_when_toggled_on() {
    assert_eq!(event_log_height(false, 10), 0);
    assert_eq!(event_log_height(true, 0), 3);
    assert_eq!(event_log_height(true, 3), 5);
    assert_eq!(event_log_height(true, 100), 8);
}

#[test]
fn copied_helper_expires_after_duration() {
    let start = Instant::now();
    let helper = CopiedHelper { shown_at: start };

    assert!(helper.visible(start + COPIED_HELPER_DURATION - Duration::from_millis(1)));
    assert!(!helper.visible(start + COPIED_HELPER_DURATION));
}

#[test]
fn copied_helper_area_sits_above_prompt_right_edge() {
    let composer = Rect::new(0, 20, 100, 3);
    let area = copied_helper_area(composer).expect("helper should fit above composer");

    assert_eq!(area.y, 19);
    assert_eq!(area.height, 1);
    assert_eq!(area.width, copied_helper_width());
    assert_eq!(area.x + area.width, 98);
}

#[test]
fn copied_helper_area_is_absent_on_top_row() {
    assert_eq!(copied_helper_area(Rect::new(0, 0, 100, 3)), None);
}

#[test]
fn voice_helper_sits_inside_composer_top_right() {
    let composer = Rect::new(4, 5, 80, 3);
    let area = voice_helper_area(composer).expect("voice helper should fit");

    assert_eq!(area.y, composer.y);
    assert_eq!(area.height, 1);
    assert_eq!(area.width, voice_helper_width());
    assert!(area.x >= composer.x);
    assert!(area.x + area.width <= composer.x + composer.width);
}

#[test]
fn rect_contains_uses_half_open_bounds() {
    let area = Rect::new(10, 20, 5, 3);

    assert!(rect_contains(area, 10, 20));
    assert!(rect_contains(area, 14, 22));
    assert!(!rect_contains(area, 15, 22));
    assert!(!rect_contains(area, 14, 23));
    assert!(!rect_contains(area, 9, 20));
    assert!(!rect_contains(area, 10, 19));
}

#[test]
fn policy_mode_switcher_cycles_all_modes() {
    assert_eq!(next_policy_mode(PolicyMode::Default), PolicyMode::AcceptAll);
    assert_eq!(next_policy_mode(PolicyMode::AcceptAll), PolicyMode::Bypass);
    assert_eq!(next_policy_mode(PolicyMode::Bypass), PolicyMode::Default);
}

#[test]
fn shift_tab_is_policy_mode_shortcut() {
    assert!(is_policy_mode_shortcut_key(KeyEvent::new(
        KeyCode::BackTab,
        KeyModifiers::NONE
    )));
    assert!(is_policy_mode_shortcut_key(KeyEvent::new(
        KeyCode::Tab,
        KeyModifiers::SHIFT
    )));
    assert!(!is_policy_mode_shortcut_key(KeyEvent::new(
        KeyCode::Tab,
        KeyModifiers::NONE
    )));
}

#[test]
fn policy_mode_labels_match_protocol_values() {
    assert_eq!(policy_mode_label(PolicyMode::Default), "default");
    assert_eq!(policy_mode_label(PolicyMode::AcceptAll), "accept_all");
    assert_eq!(policy_mode_label(PolicyMode::Bypass), "bypass");
}

#[test]
fn pretty_policy_mode_labels_are_human_readable() {
    assert_eq!(pretty_policy_mode_label(PolicyMode::Default), "Approve");
    assert_eq!(
        pretty_policy_mode_label(PolicyMode::AcceptAll),
        "Accept All"
    );
    assert_eq!(pretty_policy_mode_label(PolicyMode::Bypass), "Bypass");
}

#[test]
fn policy_mode_styles_are_distinct() {
    for dark in [true, false] {
        let theme = Theme::for_dark_background(dark);
        let colors = [
            theme.policy_mode(PolicyMode::Default).fg,
            theme.policy_mode(PolicyMode::AcceptAll).fg,
            theme.policy_mode(PolicyMode::Bypass).fg,
        ];

        for (index, color) in colors.iter().enumerate() {
            assert!(
                colors
                    .iter()
                    .enumerate()
                    .all(|(other_index, other)| index == other_index || color != other),
                "{colors:?}"
            );
        }
    }
}
