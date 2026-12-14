use super::*;

#[test]
fn open_shell_detail_updates_when_tool_output_arrives() {
    let mut app = test_app();
    app.record_tool_requested_with_id(
        "call_exec".to_string(),
        ToolTimelineEntry::new(
            "exec_command",
            r#"{"cmd":"npm test","workdir":"/project","tty":false}"#,
        ),
    );
    app.record_tool_completed(
        "call_exec",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.100 seconds\nSession id: 7\nOutput:\nstart"
                .to_string(),
        ),
    );

    let detail = app
        .timeline
        .detail_for_tool_id("call_exec")
        .expect("exec detail");
    assert!(detail.running);
    app.tool_detail_modal = Some(ToolDetailModal::new(detail, app.scroll_settings));

    app.record_tool_requested_with_id(
        "call_stdin".to_string(),
        ToolTimelineEntry::new("write_stdin", r#"{"session_id":7}"#),
    );
    app.record_tool_completed(
        "call_stdin",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.200 seconds\nSession id: 7\nOutput:\nlive chunk"
                .to_string(),
        ),
    );

    let modal = app.tool_detail_modal.as_ref().expect("modal remains open");
    let lines = tool_detail::detail_lines_for_test(modal, app.theme);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.contains("npm test"))
            .count(),
        1
    );
    assert!(lines.iter().any(|line| line == r#"workdir: "/project""#));
    assert!(lines.iter().any(|line| line.contains("start")));
    assert!(lines.iter().any(|line| line.contains("live chunk")));
}

#[test]
fn write_stdin_started_without_args_stays_hidden_and_updates_exec_row() {
    let mut app = test_app();
    app.record_tool_requested_with_id(
        "call_exec".to_string(),
        ToolTimelineEntry::new("exec_command", r#"{"cmd":"cargo test"}"#),
    );
    app.record_tool_completed(
        "call_exec",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.100 seconds\nSession id: 9\nOutput:\ncompiling"
                .to_string(),
        ),
    );

    app.record_tool_requested_with_id(
        "call_stdin".to_string(),
        ToolTimelineEntry::new("write_stdin", ""),
    );
    app.record_tool_delta("call_stdin", r#"{"session_id":9}"#);
    app.record_tool_requested_with_id(
        "call_stdin".to_string(),
        ToolTimelineEntry::new("write_stdin", r#"{"session_id":9}"#),
    );
    app.record_tool_completed(
        "call_stdin",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.200 seconds\nSession id: 9\nOutput:\nfinished"
                .to_string(),
        ),
    );

    let rows = app
        .timeline
        .render(app.theme, Rect::new(0, 0, 100, 20))
        .text
        .lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>();

    assert_eq!(rows.iter().filter(|row| row.contains("↻")).count(), 1);
    assert!(rows.iter().any(|row| row.contains("Run  cargo test")));
    assert!(rows.iter().any(|row| row.contains("finished")));
    assert!(!rows.iter().any(|row| row.contains("Write Stdin")));
    assert!(!rows.iter().any(|row| row.contains("tool call_stdin")));
}

#[test]
fn tool_approval_dialog_matches_only_matching_approval_id() {
    let approval = ConfirmDialogState::new(ConfirmDialog::ToolApproval {
        turn_id: "turn-1".into(),
        approval_id: "approval-1".to_string(),
        tool_name: "write_file".to_string(),
        reason: None,
    });
    let interrupt = ConfirmDialogState::new(ConfirmDialog::Interrupt);

    assert!(tool_approval_dialog_matches(&approval, "approval-1"));
    assert!(!tool_approval_dialog_matches(&approval, "approval-2"));
    assert!(!tool_approval_dialog_matches(&interrupt, "approval-1"));
}

#[test]
fn dialog_menu_ctrl_j_and_ctrl_k_match_arrow_navigation() {
    assert!(is_dialog_menu_previous_key(KeyEvent::new(
        KeyCode::Up,
        KeyModifiers::NONE
    )));
    assert!(is_dialog_menu_previous_key(KeyEvent::new(
        KeyCode::Char('k'),
        KeyModifiers::CONTROL
    )));
    assert!(is_dialog_menu_next_key(KeyEvent::new(
        KeyCode::Down,
        KeyModifiers::NONE
    )));
    assert!(is_dialog_menu_next_key(KeyEvent::new(
        KeyCode::Char('j'),
        KeyModifiers::CONTROL
    )));
    assert!(!is_dialog_menu_next_key(KeyEvent::new(
        KeyCode::Char('j'),
        KeyModifiers::NONE
    )));
}

#[test]
fn line_with_gap_keeps_right_content_at_edge_when_possible() {
    let line = line_with_gap(
        vec![Span::raw("left")],
        vec![Span::raw("right")],
        12,
        Style::default(),
    );
    let rendered = line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert_eq!(rendered, "left   right");
}

#[test]
fn context_window_counter_formats_compact_and_hovered_labels() {
    let usage = ContextWindowCounter {
        used_tokens: 15_800,
        max_tokens: 1_000_000,
        hovered: false,
    };
    assert_eq!(usage.label(), "│ 1.58% │");

    let hovered = ContextWindowCounter {
        hovered: true,
        ..usage
    };
    assert_eq!(hovered.label(), "│ 15K / 1.0M │");
}

#[test]
fn context_window_lookup_prefers_active_provider_metadata() {
    assert_eq!(
        context_window_for_provider_model("anthropic", "claude-sonnet-4-6"),
        Some(1_000_000)
    );
    assert_eq!(
        context_window_for_provider_model("claude-code", "claude-sonnet-4-6"),
        Some(1_000_000)
    );
}

#[test]
fn tool_entry_from_display_payload_preserves_arguments() {
    let entry = tool_entry_from_display_payload(
        Some("read_file".to_string()),
        Some(serde_json::json!({"path": "crates/roder-ext-claude-code"})),
    );

    assert_eq!(entry.name, "read_file");
    assert!(entry.arguments.contains("roder-ext-claude-code"));
}

#[test]
fn context_window_uses_latest_request_when_usage_aggregates_requests() {
    let mut input = 0;
    let mut output = 0;
    let mut turn_total = 0;
    let mut thread_total = 0;
    let mut context_total = 0;

    // Two requests of a Claude Code turn, then the turn result that sums them.
    for usage in [
        TokenUsage::new(43_855, 16, 43_871),
        TokenUsage::new(44_021, 138, 44_159),
        TokenUsage::new(87_876, 154, 88_030).with_context_tokens(Some(44_159)),
    ] {
        record_usage_counters(
            &mut input,
            &mut output,
            &mut turn_total,
            &mut thread_total,
            &mut context_total,
            usage,
        );
    }

    assert_eq!(context_total, 44_159);
    assert_eq!(turn_total, 88_030);
    assert_eq!(thread_total, 88_030);
}

#[test]
fn usage_accounting_tracks_latest_context_window_separately_from_thread_total() {
    let mut input = 0;
    let mut output = 0;
    let mut turn_total = 0;
    let mut thread_total = 0;
    let mut context_total = 0;

    record_usage_counters(
        &mut input,
        &mut output,
        &mut turn_total,
        &mut thread_total,
        &mut context_total,
        TokenUsage::new(10_000, 1_000, 11_000),
    );
    record_usage_counters(
        &mut input,
        &mut output,
        &mut turn_total,
        &mut thread_total,
        &mut context_total,
        TokenUsage::new(10_500, 1_500, 12_000),
    );

    assert_eq!(input, 10_500);
    assert_eq!(output, 1_500);
    assert_eq!(turn_total, 12_000);
    assert_eq!(thread_total, 12_000);
    assert_eq!(context_total, 12_000);

    input = 0;
    output = 0;
    turn_total = 0;
    record_usage_counters(
        &mut input,
        &mut output,
        &mut turn_total,
        &mut thread_total,
        &mut context_total,
        TokenUsage::new(20_000, 2_000, 22_000),
    );

    assert_eq!(thread_total, 34_000);
    assert_eq!(context_total, 22_000);
}

#[test]
fn working_status_label_reflects_server_side_compaction() {
    assert_eq!(working_status_label(false), "Working");
    assert_eq!(working_status_label(true), "Compacting context");
}

#[test]
fn compaction_updates_one_native_marker_without_replacing_other_notices() {
    let mut app = test_app();
    app.record_local_compaction_started(336_000, Some(1623));
    let active = app.timeline.native_messages(app.theme);
    assert_eq!(active.last().unwrap().role, "Compacting");
    app.timeline.push_system("Unrelated notice");
    app.record_local_compaction_completed(336_000, 24_000, Some(46_000));
    let rows = app.timeline.native_messages(app.theme);
    assert_eq!(rows.len(), active.len() + 1);
    let result = &rows[active.len() - 1];
    assert_eq!(result.role, "Compaction");
    assert_eq!(result.text, "Context compacted: ~336K → ~24K tokens · 46s");
    assert_eq!(rows.last().unwrap().text, "Unrelated notice");
    assert_eq!(active.last().unwrap().role, "Compacting");
    app.record_local_compaction_started(24_000, None);
    app.reset_active_turn_counters();
    let next = app.timeline.native_messages(app.theme);
    assert_eq!(next.len(), rows.len() + 1);
    assert_eq!(next.last().unwrap().text, "Context compaction interrupted");
}

#[test]
fn compaction_messages_include_token_and_duration_summary() {
    assert_eq!(
        format_compaction_started(Some(120_000), Some(42)),
        "Compacting context... (42 items, ~120K tokens)"
    );
    assert_eq!(
        format_compaction_started(Some(18_500), None),
        "Compacting context... (~18K tokens)"
    );
    assert_eq!(
        format_compaction_completed(
            Some(120_000),
            Some(18_000),
            Some(Duration::from_millis(1_400))
        ),
        "Context compacted: ~120K → ~18K tokens · 1.4s."
    );
    assert_eq!(
        format_compaction_completed(Some(50_000), None, Some(Duration::from_millis(320))),
        "Context compacted: ~50K tokens before · 320ms."
    );
    assert_eq!(
        format_compaction_completed(None, None, None),
        "Context compacted."
    );
}

#[test]
fn working_status_sheen_highlights_one_character_then_loops() {
    let theme = Theme::for_dark_background(true);
    assert_eq!(WORKING_SHEEN_LOOP_FRAMES, TOP_STATUS_ANIMATION_FPS);
    const { assert!(WORKING_SHEEN_ACTIVE_FRAMES < TOP_STATUS_ANIMATION_FPS) };
    assert_ne!(theme.working_sheen, Color::Indexed(231));
    let spans = working_status_spans("Working", 0, theme);
    assert_eq!(spans_text(&spans), "Working");
    assert!(
        spans
            .iter()
            .any(|span| span.style.fg == Some(theme.working_sheen))
    );
    assert!(
        spans
            .iter()
            .any(|span| span.style.fg == Some(theme.working))
    );

    let resting = working_status_spans("Working", WORKING_SHEEN_ACTIVE_FRAMES, theme);
    assert_eq!(spans_text(&resting), "Working");
    assert!(
        resting
            .iter()
            .all(|span| span.style.fg == Some(theme.working))
    );

    let looped = working_status_spans("Working", WORKING_SHEEN_LOOP_FRAMES, theme);
    assert_eq!(looped, spans);
}

#[test]
fn reasoning_heading_parses_for_working_status_override() {
    assert_eq!(
        reasoning_heading_from_delta("\n**Analyzing potential app-server issues**\n\nBody")
            .as_deref(),
        Some("Analyzing potential app-server issues")
    );
    assert_eq!(reasoning_heading_from_delta("regular thinking"), None);
}

#[test]
fn working_footer_uses_override_until_turn_reset() {
    let mut app = test_app();
    app.active_turn_id = Some("turn-test".to_string());
    app.working_status
        .push_delta("**Inspect recent changes**\n\nChecking files.");

    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 1));
    app.footer().render(buffer.area, &mut buffer);
    let line = buffer_row_cells(&buffer, 0)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();
    assert!(line.contains("Inspect recent changes"));

    app.reset_active_turn_counters();
    let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 1));
    app.footer().render(buffer.area, &mut buffer);
    let line = buffer_row_cells(&buffer, 0)
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>();
    assert!(line.contains("Working"));
    assert!(!line.contains("Inspect recent changes"));
}

#[test]
fn reasoning_token_count_is_extracted_from_provider_metadata() {
    let metadata = serde_json::json!({
        "usage": {
            "output_tokens_details": {
                "reasoning_tokens": 2048
            }
        }
    });

    assert_eq!(
        reasoning_tokens_from_provider_metadata(&metadata),
        Some(2048)
    );
}

#[test]
fn context_window_counter_hitbox_uses_hover_width_at_right_edge() {
    let usage = ContextWindowCounter {
        used_tokens: 15_800,
        max_tokens: 1_000_000,
        hovered: false,
    };
    assert!(usage.hit_test(120, 0, 108));
    assert!(usage.hit_test(120, 0, 119));
    assert!(!usage.hit_test(120, 0, 100));
    assert!(!usage.hit_test(120, 1, 119));
}
