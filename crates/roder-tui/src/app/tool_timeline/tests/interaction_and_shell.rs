use super::*;

#[test]
fn entering_timeline_on_a_long_reply_keeps_offscreen_tools_out_of_focus() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "old", "glob", r#"{"pattern":"*.rs"}"#);
    timeline.record_tool_completed("old", false, None);
    timeline.push_user("recent prompt");
    for i in 0..35 {
        timeline.push_system(format!("recent line {i}"));
    }
    timeline.follow_latest();
    let area = Rect::new(0, 0, 80, 12);
    timeline.render(dark_theme(), area);
    let tail = timeline.scroll_offset();
    timeline.focus_latest();
    timeline.render(dark_theme(), area);
    assert_eq!(timeline.scroll_offset(), tail);
    assert_eq!(timeline.selected, None);
    timeline.handle_key(key(KeyCode::Up));
    assert_eq!(timeline.selected, Some(0));
}

#[test]
fn manual_scroll_can_place_the_tail_halfway_up_without_changing_end() {
    let mut timeline = TimelineState::default();
    for index in 0..40 {
        timeline.push_system(format!("event {index}"));
    }
    let bottom = render_at(&mut timeline, 100, 20).scroll;
    assert!(timeline.saved_scroll().is_none());
    timeline.focus_latest();
    timeline.handle_key(key(KeyCode::PageDown));
    let past_end = render_at(&mut timeline, 100, 20).scroll;
    assert_eq!(past_end, bottom + 10 - BOTTOM_PADDING_ROWS);
    timeline.handle_key(key(KeyCode::PageDown));
    assert_eq!(render_at(&mut timeline, 100, 20).scroll, past_end);
    timeline.handle_key(key(KeyCode::End));
    assert_eq!(render_at(&mut timeline, 100, 20).scroll, bottom);
    assert!(timeline.saved_scroll().is_none());
}

#[test]
fn reader_stays_on_same_item_across_reflow_prepend_and_streaming() {
    let mut timeline = TimelineState::default();
    timeline.push_user("wrap these words across several lines on a narrow display");
    timeline.push_system("reading here");
    for index in 0..20 {
        timeline.push_system(format!("event {index}"));
    }
    render_at(&mut timeline, 100, 8);
    let target = timeline.render_cache.as_ref().unwrap().items[1]
        .last_row
        .unwrap();
    timeline.focus_latest();
    timeline.scroll_to(target);
    render_at(&mut timeline, 100, 8);
    let narrow = render_at(&mut timeline, 22, 10);
    assert!(narrow.scroll > target);
    assert_eq!(timeline.hit_rows.first(), Some(&(0, 1)));
    timeline.prepend_history(vec![
        roder_protocol::Item::UserMessage {
            id: "older".into(),
            text: "older history".into(),
            images: Vec::new(),
            status: None,
        }
        .into(),
    ]);
    timeline.push_assistant_delta_immediate("live update", None);
    render_at(&mut timeline, 100, 8);
    assert_eq!(timeline.hit_rows.first(), Some(&(0, 2)));
    let distance = timeline.saved_scroll().unwrap();
    let expected = timeline.scroll_offset();
    timeline.follow_latest();
    render_at(&mut timeline, 100, 8);
    timeline.restore_scroll(distance);
    assert_eq!(render_at(&mut timeline, 100, 8).scroll, expected);
}

#[test]
fn timeline_brackets_jump_to_prompts_and_completed_replies() {
    let mut timeline = TimelineState::default();
    for index in 0..5 {
        timeline.push_user(format!("question {index}"));
        timeline.restore_assistant(
            "answer".into(),
            None,
            Some(NativeCompletedReply {
                saved_turn: None,
                elapsed: None,
            }),
        );
    }
    timeline.focus_latest();
    timeline.handle_key(key(KeyCode::Home));
    render_at(&mut timeline, 100, 5);
    for (ch, index) in [(']', 2), ('{', 1), ('}', 3), ('[', 2)] {
        assert!(timeline.handle_key(key(KeyCode::Char(ch))));
        render_at(&mut timeline, 100, 5);
        assert_eq!(timeline.hit_rows.first(), Some(&(0, index)));
    }
}

#[test]
fn space_is_not_consumed_by_timeline_focus() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"src/main.rs"}"#,
    );

    timeline.focus_latest();
    assert!(!timeline.handle_key(key(KeyCode::Char(' '))));
}

#[test]
fn keyboard_and_mouse_can_scroll_timeline() {
    let mut timeline = TimelineState::default();
    for index in 0..20 {
        timeline.push_system(format!("event {index}"));
    }

    timeline.focus_latest();
    assert!(timeline.handle_key(key(KeyCode::PageUp)));
    let first_scroll = timeline
        .render(dark_theme(), Rect::new(0, 0, 100, 5))
        .scroll;

    let wheel = mouse_event(MouseEventKind::ScrollDown, 2, 4);
    assert!(timeline.handle_mouse(wheel));
    timeline.finish_scroll_for_test();
    let second_scroll = timeline
        .render(dark_theme(), Rect::new(0, 0, 100, 5))
        .scroll;
    assert!(second_scroll >= first_scroll);
}

#[test]
fn mouse_wheel_scrolls_fast_and_reverses_direction_immediately() {
    let mut timeline = TimelineState::new(
        ScrollSettings {
            acceleration_enabled: false,
            fixed_rows_per_tick: 10.0,
            smooth: true,
        },
        TimelineSettings::default(),
    );
    for index in 0..40 {
        timeline.push_system(format!("event {index}"));
    }
    let area = Rect::new(0, 0, 100, 5);
    let at_bottom = timeline.render(dark_theme(), area).scroll;

    let wheel_up = mouse_event(MouseEventKind::ScrollUp, 2, 4);
    assert!(timeline.handle_mouse(wheel_up));
    timeline.finish_scroll_for_test();
    let after_up = timeline.render(dark_theme(), area).scroll;

    assert_eq!(at_bottom - after_up, 10);

    let wheel_down = mouse_event(MouseEventKind::ScrollDown, 2, 4);
    assert!(timeline.handle_mouse(wheel_down));
    timeline.finish_scroll_for_test();
    let after_down = timeline.render(dark_theme(), area).scroll;

    assert_eq!(after_down, at_bottom);
}

#[test]
fn wheel_glides_and_a_click_or_key_stops_it() {
    let area = Rect::new(0, 0, 100, 5);
    for stop in ["click", "key", "prompt"] {
        let mut timeline = TimelineState::default();
        for index in 0..40 {
            timeline.push_system(format!("event {index}"));
        }
        let bottom = timeline.render(dark_theme(), area).scroll;
        timeline.handle_mouse(mouse_event(MouseEventKind::ScrollUp, 2, 4));
        let now = std::time::Instant::now();
        let moved = timeline.advance_scroll(now);
        assert!((-9..0).contains(&moved), "first frame moved {moved}");
        assert_eq!(
            timeline.render(dark_theme(), area).scroll,
            bottom.saturating_add_signed(moved)
        );
        assert!(timeline.next_scroll_frame(now).is_some());
        match stop {
            "click" => drop(timeline.handle_mouse(left_click(2, 3))),
            "key" => drop(timeline.handle_key(key(KeyCode::PageUp))),
            _ => timeline.push_user("next"),
        }
        assert_eq!(timeline.next_scroll_frame(now), None, "{stop}");
    }
}

#[test]
fn page_keys_use_viewport_sized_scroll_steps() {
    let mut timeline = TimelineState::default();
    for index in 0..80 {
        timeline.push_system(format!("event {index}"));
    }
    let area = Rect::new(0, 0, 100, 30);
    let at_bottom = timeline.render(dark_theme(), area).scroll;

    timeline.focus_latest();
    assert!(timeline.handle_key(key(KeyCode::PageUp)));
    let after_page_up = timeline.render(dark_theme(), area).scroll;

    assert_eq!(at_bottom - after_page_up, usize::from(area.height - 1));
}

#[test]
fn timeline_auto_follows_streaming_deltas() {
    let mut timeline = TimelineState::default();
    for index in 0..8 {
        timeline.push_system(format!("event {index}"));
    }

    let first = render_at(&mut timeline, 100, 5);
    let first_scroll = first.scroll;

    timeline.push_reasoning_delta("line 1");
    timeline.push_reasoning_delta("\nline 2\nline 3\nline 4");
    let second = render_at(&mut timeline, 100, 5);

    assert!(second.scroll > first_scroll);
    let visible = visible_lines(&mut timeline, 5);
    assert!(visible.iter().any(|line| line.contains("line 4")));
    assert_eq!(visible[2], "");
    assert_eq!(visible[3], "");
    assert_eq!(visible[4], "");
}

#[test]
fn timeline_manual_scroll_disables_auto_follow_until_end() {
    let mut timeline = TimelineState::default();
    for index in 0..12 {
        timeline.push_system(format!("event {index}"));
    }
    render_at(&mut timeline, 100, 5);

    timeline.focus_latest();
    assert!(timeline.handle_key(key(KeyCode::PageUp)));
    let scrolled = render_at(&mut timeline, 100, 5);
    timeline.push_system("event after manual scroll");
    let after_push = render_at(&mut timeline, 100, 5);
    assert_eq!(after_push.scroll, scrolled.scroll);

    assert!(timeline.handle_key(key(KeyCode::End)));
    let followed = visible_lines(&mut timeline, 5);
    assert!(
        followed
            .iter()
            .any(|line| line.contains("event after manual scroll"))
    );
}

#[test]
fn mouse_click_selects_and_second_click_expands_tool() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_1", "glob", r#"{"pattern":"**/*.rs"}"#);
    timeline.record_tool_completed("call_1", false, Some("src/main.rs".to_string()));
    timeline.render(dark_theme(), Rect::new(0, 4, 100, 10));

    let click = left_click(2, 4);
    assert!(timeline.handle_mouse(click));
    assert!(timeline.handle_mouse(click));

    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line.contains("src/main.rs")));
}

#[test]
fn mouse_button_up_on_expanded_tool_does_not_reopen_it() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_1", "glob", r#"{"pattern":"**/*.rs"}"#);
    timeline.record_tool_completed("call_1", false, Some("src/main.rs".to_string()));
    timeline.fold_state.set_expanded("call_1", true);
    timeline.selected = Some(0);
    timeline.render(dark_theme(), Rect::new(0, 4, 100, 10));

    let down = left_click(2, 4);
    let up = MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        ..down
    };

    assert!(timeline.handle_mouse(down));
    assert!(timeline.handle_mouse(up));
    assert!(!timeline.fold_state.is_expanded("call_1"));
}

#[test]
fn tool_rows_show_each_tools_own_runtime() {
    let mut timeline = TimelineState::default();
    for (id, command) in [
        ("call_1", "first"),
        ("call_2", "second"),
        ("call_3", "third"),
    ] {
        timeline.record_tool_requested(
            id.to_string(),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"{command}"}}"#)),
        );
    }

    let base = time::OffsetDateTime::UNIX_EPOCH;
    let runtimes = [
        time::Duration::milliseconds(400),
        time::Duration::seconds(14),
        time::Duration::seconds(146),
    ];
    for (index, runtime) in runtimes.into_iter().enumerate() {
        if let TimelineItemKind::Tool(tool) = &mut timeline.items[index].kind {
            // Start times are far apart so a gap-based column would disagree.
            tool.started_at = base + time::Duration::minutes(index as i64 * 10);
            tool.finished_at = Some(tool.started_at + runtime);
            tool.status = ToolTimelineStatus::Completed;
        }
    }

    let lines = rendered_lines(&mut timeline);
    assert!(lines[0].trim_end().ends_with(" 0.4s"), "{}", lines[0]);
    assert!(lines[1].trim_end().ends_with(" 14s"), "{}", lines[1]);
    assert!(lines[2].trim_end().ends_with(" 2m 26s"), "{}", lines[2]);
    // The duration column is fixed-width, so timestamps start in the same column.
    let ts_col = |line: &str| line.find("00:").expect("timestamp");
    assert_eq!(ts_col(&lines[0]), ts_col(&lines[1]));
    assert_eq!(ts_col(&lines[1]), ts_col(&lines[2]));
}

#[test]
fn running_tool_row_counts_up_until_completion() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "shell",
        r#"{"command":"sleep 30"}"#,
    );
    let TimelineItemKind::Tool(tool) = &mut timeline.items[0].kind else {
        panic!("expected tool");
    };
    assert_eq!(tool.finished_at, None);
    let now = tool.started_at + time::Duration::seconds(12);
    assert_eq!(tool.elapsed(now), time::Duration::seconds(12));
    tool.started_at -= time::Duration::seconds(30);
    let row = rendered_lines(&mut timeline)[0].trim_end().to_string();
    assert!(row.ends_with(" 30s") || row.ends_with(" 31s"), "{row}");

    timeline.record_tool_completed("call_1", false, None);
    let TimelineItemKind::Tool(tool) = &timeline.items[0].kind else {
        panic!("expected tool");
    };
    let finished_at = tool.finished_at.expect("finished_at set on completion");
    let later = finished_at + time::Duration::hours(1);
    assert_eq!(tool.elapsed(later), finished_at - tool.started_at);
}

#[test]
fn running_shell_tool_renders_live_tail_as_raw_terminal_rows() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_shell",
        "shell",
        r#"{"command":"make test"}"#,
    );
    let output = (1..=15)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    timeline.record_tool_output_delta("call_shell", &output);

    let lines = rendered_lines(&mut timeline);

    let output_rows = lines
        .iter()
        .filter(|line| line.starts_with("line "))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(output_rows.len(), 15);
    assert!(!output_rows.iter().any(|line| line.contains('↳')));
    assert!(output_rows.iter().any(|line| line.contains("line 1")));
    assert!(output_rows.iter().any(|line| line.contains("line 15")));
}

#[test]
fn expanded_shell_tool_scrolls_completed_output_to_bottom() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_shell",
        "exec_command",
        r#"{"cmd":"npm test"}"#,
    );
    let output = (1..=40)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    timeline.record_tool_completed("call_shell", false, Some(output));
    timeline.fold_state.set_expanded("call_shell", true);

    let lines = rendered_lines_at(&mut timeline, 100, 80);

    let output_rows = lines
        .iter()
        .filter(|line| line.starts_with("line "))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(output_rows.len(), 24);
    assert!(!output_rows.iter().any(|line| line.ends_with("line 1")));
    assert!(!output_rows.iter().any(|line| line.ends_with("line 16")));
    assert!(output_rows.iter().any(|line| line.ends_with("line 17")));
    assert!(output_rows.iter().any(|line| line.ends_with("line 40")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("output scrolled") && line.contains("16 earlier lines"))
    );
}

#[test]
fn shell_output_renders_truecolor_ansi_without_gutter() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_shell",
        "shell",
        r#"{"command":"printf"}"#,
    );
    timeline.record_tool_output_delta("call_shell", "plain \u{1b}[38;2;12;34;56mrgb\u{1b}[0m tail");

    let render = render_at(&mut timeline, 100, 20);
    let line = render
        .text
        .lines
        .iter()
        .find(|line| line_text(line).contains("plain rgb tail"))
        .expect("terminal output should render");

    let rendered = line_text(line);
    assert_eq!(rendered, "plain rgb tail");
    assert!(!rendered.contains('↳'));
    assert!(line.spans.iter().any(|span| {
        span.content.as_ref() == "rgb" && span.style.fg == Some(Color::Rgb(12, 34, 56))
    }));
}

#[test]
fn stdin_session_updates_append_to_original_exec_row() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_exec",
        "exec_command",
        r#"{"cmd":"npm test"}"#,
    );
    timeline.record_tool_completed("call_exec", false, Some("first chunk".to_string()));

    timeline.record_tool_session_update("call_exec", false, Some("second chunk".to_string()), true);

    assert_eq!(
        timeline
            .items
            .iter()
            .filter(|item| matches!(item.kind, TimelineItemKind::Tool(_)))
            .count(),
        1
    );
    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line.contains("Run  npm test")));
    assert!(lines.iter().any(|line| line.contains("first chunk")));
    assert!(lines.iter().any(|line| line.contains("second chunk")));
    assert!(!lines.iter().any(|line| line.contains("Write Stdin")));
}

#[test]
fn collapsed_exec_is_a_single_summary_and_expands_to_the_raw_command() {
    let mut timeline = TimelineState::default();
    let command = "rg -ni 'todo|plan' crates/tui -g '*.rs' | head -65";
    record_tool(
        &mut timeline,
        "call_exec",
        "exec_command",
        &serde_json::json!({"cmd": command, "workdir": "/private/work"}).to_string(),
    );
    timeline.record_tool_completed("call_exec", false, Some("match.rs:1:todo".to_string()));
    let lines = rendered_lines_at(&mut timeline, 80, 10);
    let visible: Vec<_> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(visible, ["● ▶ Search  “todo|plan” in crates/tui"]);

    let narrow = render_at(&mut timeline, 26, 10);
    assert!(narrow.text.lines[0].width() <= 26);
    assert!(line_text(&narrow.text.lines[0]).contains("Search"));

    timeline.set_tool_expanded("call_exec", true);
    let lines = rendered_lines_at(&mut timeline, 100, 10);
    assert!(lines.iter().any(|line| line.contains(command)));
    assert!(lines.iter().any(|line| line == "match.rs:1:todo"));
    assert_eq!(
        timeline
            .detail_for_tool_id("call_exec")
            .unwrap()
            .command
            .as_deref(),
        Some(command)
    );
}

#[test]
fn exec_with_no_output_can_still_expand_to_show_the_command() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "silent",
        "exec_command",
        r#"{"cmd":"git status --short"}"#,
    );
    timeline.record_tool_completed("silent", false, None);
    assert!(timeline.item_can_expand(0));
    timeline.fold_state.set_expanded("silent", true);
    assert!(
        rendered_lines(&mut timeline)
            .iter()
            .any(|line| line.contains("$ git status --short"))
    );
}

#[test]
fn new_shell_tool_collapses_previous_shell_output() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_one", "shell", r#"{"command":"first"}"#);
    timeline.record_tool_completed("call_one", false, Some("previous output".to_string()));
    timeline.fold_state.set_expanded("call_one", true);

    record_tool(
        &mut timeline,
        "call_two",
        "shell",
        r#"{"command":"second"}"#,
    );

    assert!(!timeline.fold_state.is_expanded("call_one"));
    let lines = rendered_lines(&mut timeline);
    assert!(!lines.iter().any(|line| line.contains("previous output")));
}

#[test]
fn clicking_shell_tool_requests_detail_modal() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "shell",
        r#"{"command":"make test"}"#,
    );
    timeline.record_tool_completed(
        "call_1",
        false,
        Some("Exit code: 0\nWall time: 1.000 seconds\nOutput:\nok".to_string()),
    );
    timeline.render(dark_theme(), Rect::new(0, 3, 100, 10));

    let click = left_click(2, 3);

    assert!(timeline.handle_mouse(click));
    let detail = timeline
        .take_requested_detail()
        .expect("shell tool click should request detail modal");
    assert_eq!(detail.command.as_deref(), Some("make test"));
    assert_eq!(detail.tool_id.as_deref(), Some("call_1"));
    assert!(detail.output.as_deref().unwrap().contains("Output:\nok"));
}

#[test]
fn clicking_non_shell_tool_does_not_request_detail_modal() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    timeline.record_tool_completed("call_1", false, Some("contents".to_string()));
    timeline.render(dark_theme(), Rect::new(0, 3, 100, 10));

    let click = left_click(2, 3);

    assert!(timeline.handle_mouse(click));
    assert!(timeline.take_requested_detail().is_none());
}

#[test]
fn mcp_calls_open_their_arguments_and_result() {
    let mut timeline = TimelineState::default();
    let args = r#"{"query":"open tabs"}"#;
    // The name must not make this look like a shell command.
    record_tool(&mut timeline, "call_1", "mcp__probe__run_shell", args);
    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line.contains('▶')), "{lines:#?}");

    timeline.render(dark_theme(), Rect::new(0, 3, 100, 10));
    assert!(timeline.handle_mouse(left_click(2, 3)));
    let detail = timeline.take_requested_detail().expect("running MCP call");
    assert!(detail.running);
    assert_eq!(detail.command, None);
    assert_eq!(detail.arguments, args);

    timeline.record_tool_completed("call_1", false, Some("3 tabs".to_string()));
    timeline.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::empty()));
    let detail = timeline.take_requested_detail().expect("finished MCP call");
    assert_eq!(detail.output.as_deref(), Some("3 tabs"));
}

#[test]
fn ending_a_turn_stops_only_unfinished_mcp_calls() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "mcp", "mcp__probe__wait", "{}");
    record_tool(&mut timeline, "shell", "exec_command", r#"{"cmd":"serve"}"#);
    timeline.stop_running_mcp_calls();
    let detail = timeline.detail_for_tool_id("mcp").unwrap();
    assert!(detail.failed && detail.output.is_some());
    assert!(timeline.detail_for_tool_id("shell").unwrap().running);
}

#[test]
fn clicking_error_row_requests_detail_modal_with_body() {
    let mut timeline = TimelineState::default();
    timeline.push_error(
        "Synthetic Chat Completions error 502 Bad Gateway: provider server error\n\n--- response body ---\n{\"error\":\"upstream timeout\"}",
    );
    timeline.render(dark_theme(), Rect::new(0, 3, 100, 10));

    let click = left_click(2, 3);

    assert!(timeline.handle_mouse(click));
    let detail = timeline
        .take_requested_detail()
        .expect("error row click should request detail modal");
    assert!(detail.failed);
    assert!(detail.command.is_none());
    assert!(
        detail
            .output
            .as_deref()
            .unwrap()
            .contains("502 Bad Gateway")
    );
    assert!(
        detail
            .output
            .as_deref()
            .unwrap()
            .contains("upstream timeout")
    );
}

#[test]
fn enter_on_selected_error_row_requests_detail_modal() {
    let mut timeline = TimelineState::default();
    timeline.push_error("Synthetic Chat Completions error 502: provider server error");
    // Select the error row (it's the only non-message selectable item).
    timeline.selected = Some(0);
    timeline.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::empty()));

    let detail = timeline
        .take_requested_detail()
        .expect("Enter on error row should request detail modal");
    assert!(detail.failed);
    assert!(detail.output.as_deref().unwrap().contains("502"));
}

#[test]
fn a_shell_row_without_its_command_is_not_blank() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_1", "shell", "");
    let lines = rendered_lines(&mut timeline);
    assert!(
        lines.iter().any(|line| line.contains("Run  shell command")),
        "{lines:#?}"
    );
}
