use super::*;

#[test]
fn mouse_hit_testing_accounts_for_wrapped_tool_rows() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "grep",
        r#"{"query":"123456789012345","path":"."}"#,
    );
    record_tool(
        &mut timeline,
        "call_2",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    timeline.render(dark_theme(), Rect::new(0, 10, 30, 10));

    let row = timeline
        .hit_rows
        .iter()
        .find_map(|(row, index)| (*index == 1).then_some(*row))
        .expect("second tool should have a visible hit row");

    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 2,
        row,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };

    assert!(timeline.handle_mouse(click));
    assert_eq!(timeline.selected, Some(1));
}

#[test]
fn timeline_emits_transcript_and_tool_regions_for_visible_rows() {
    let mut timeline = TimelineState::default();
    timeline.push_user("inspect this");
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    let area = Rect::new(0, 2, 80, 10);
    timeline.render(dark_theme(), area);

    let regions = timeline.interactive_regions(area, "thread-a", "turn-a");

    assert!(
        regions.iter().any(|region| matches!(
            &region.kind,
            RegionKind::TranscriptMessage {
                thread_id,
                turn_id,
                message_idx: 0,
            } if thread_id == "thread-a" && turn_id == "turn-a"
        )),
        "missing transcript message region: {regions:?}"
    );
    assert!(
        regions.iter().any(|region| matches!(
            &region.kind,
            RegionKind::ToolCallBlock {
                call_id,
                expanded: false,
            } if call_id == "call_1"
        )),
        "missing tool call region: {regions:?}"
    );
}

#[test]
fn tool_fold_state_is_keyed_by_stable_call_id() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    timeline.record_tool_completed("call_1", false, Some("contents".to_string()));
    timeline.render(dark_theme(), Rect::new(0, 3, 80, 10));

    let click = left_click(2, 3);
    assert!(timeline.handle_mouse(click));
    assert!(timeline.handle_mouse(click));

    let regions = timeline.interactive_regions(Rect::new(0, 3, 80, 10), "thread-a", "turn-a");
    assert!(regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::ToolCallBlock {
            call_id,
            expanded: true,
        } if call_id == "call_1"
    )));
}

#[test]
fn tool_fold_state_persists_through_thread_scoped_extension_state() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    timeline.record_tool_completed("call_1", false, Some("contents".to_string()));
    timeline.render(dark_theme(), Rect::new(0, 3, 80, 10));

    let click = left_click(2, 3);
    assert!(timeline.handle_mouse(click));
    assert!(timeline.handle_mouse(click));

    let record = timeline.fold_state_record("thread-a").unwrap();
    assert_eq!(
        record.scope,
        ExtensionStoreScope::Thread {
            thread_id: "thread-a".to_string()
        }
    );

    let mut resumed = TimelineState::default();
    resumed.record_tool_requested(
        "call_1".to_string(),
        ToolTimelineEntry::new("read_file", r#"{"path":"README.md"}"#),
    );
    resumed.record_tool_completed("call_1", false, Some("contents".to_string()));
    resumed
        .restore_fold_state_record(&record, "thread-a")
        .unwrap();
    resumed.render(dark_theme(), Rect::new(0, 3, 80, 10));

    let regions = resumed.interactive_regions(Rect::new(0, 3, 80, 10), "thread-a", "turn-a");
    assert!(regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::ToolCallBlock {
            call_id,
            expanded: true,
        } if call_id == "call_1"
    )));
}

#[test]
fn timeline_emits_url_and_file_reference_regions_from_transcript_text() {
    let mut timeline = TimelineState::default();
    timeline.push_system("See https://example.com and crates/roder-tui/src/app.rs:42");
    let area = Rect::new(0, 2, 100, 10);
    timeline.render(dark_theme(), area);

    let regions = timeline.interactive_regions(area, "thread-a", "turn-a");

    assert!(regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::Url(url) if url == "https://example.com"
    )));
    assert!(regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::FileReference { path, line: Some(42) }
            if path == std::path::Path::new("crates/roder-tui/src/app.rs")
    )));
}

#[test]
fn timeline_virtualization_render_bounds_rendered_text_to_visible_window() {
    let mut timeline = TimelineState::default();
    for index in 0..1_000 {
        timeline.push_system(format!("event {index}"));
    }

    let render = render_at(&mut timeline, 100, 6);

    assert!(render.scroll > 0);
    assert!(
        render.text.lines.len() <= 18,
        "rendered {} lines instead of a viewport-sized window",
        render.text.lines.len()
    );
    assert!(
        visible_lines(&mut timeline, 6)
            .iter()
            .any(|line| line.contains("event 999"))
    );
}

#[test]
fn timeline_virtualization_render_keeps_bottom_padding_at_end() {
    let mut timeline = TimelineState::default();
    timeline.push_system("last visible event");

    let visible = visible_lines(&mut timeline, 4);

    assert!(
        visible
            .iter()
            .any(|line| line.contains("last visible event"))
    );
    assert_eq!(&visible[1..], ["", "", ""]);
}

#[test]
fn timeline_virtualization_interaction_keeps_visible_hit_rows_clickable() {
    let mut timeline = TimelineState::default();
    for index in 0..20 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("shell", format!(r#"{{"command":"echo {index}"}}"#)),
        );
    }
    let area = Rect::new(0, 0, 100, 5);
    timeline.render(dark_theme(), area);

    let visible_rows = timeline.hit_rows.clone();
    let (row, index) = *visible_rows.last().expect("visible row");
    assert!(index < timeline.items.len());

    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 2,
        row,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert!(timeline.handle_mouse(click));
    assert_eq!(timeline.selected, Some(index));
}

#[test]
fn timeline_virtualization_interaction_does_not_click_offscreen_items() {
    let mut timeline = TimelineState::default();
    for index in 0..30 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("shell", format!(r#"{{"command":"echo {index}"}}"#)),
        );
    }
    let area = Rect::new(0, 10, 100, 4);
    timeline.render(dark_theme(), area);

    let offscreen_click = left_click(2, 0);

    assert!(!timeline.handle_mouse(offscreen_click));
    assert_eq!(timeline.selected, None);
}

#[test]
fn timeline_virtualization_interaction_overflow_row_still_reveals_tools() {
    let mut timeline = TimelineState::default();
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"file-{index}.rs"}}"#)),
        );
    }
    timeline.focus_latest();
    timeline.handle_key(key(KeyCode::Home));
    render_at(&mut timeline, 100, 5);

    let overflow_row = timeline
        .hit_rows
        .iter()
        .find_map(|(row, index)| (*index == TOOL_OVERFLOW_INDEX).then_some(*row))
        .expect("overflow row should be visible");
    let click = left_click(2, overflow_row);

    assert!(timeline.handle_mouse(click));
    assert!(timeline.show_all_tools);
}

#[test]
fn timeline_virtualization_interaction_auto_follow_uses_virtual_scroll() {
    let mut timeline = TimelineState::default();
    for index in 0..12 {
        timeline.push_system(format!("event {index}"));
    }
    let area = Rect::new(0, 0, 100, 5);
    let first_scroll = timeline.render(dark_theme(), area).scroll;

    timeline.push_system("latest event");
    let followed = timeline.render(dark_theme(), area);

    assert!(followed.scroll > first_scroll);
    assert!(
        visible_lines(&mut timeline, 5)
            .iter()
            .any(|line| line.contains("latest event"))
    );
}

#[test]
fn timeline_reuses_cached_static_render_while_scrolling() {
    let mut timeline = TimelineState::default();
    for index in 0..80 {
        timeline.push_assistant_delta(&format!("assistant message {index}"), None);
    }

    let area = Rect::new(0, 0, 80, 8);
    let first = timeline.render(dark_theme(), area);
    assert!(first.scroll > 0);
    assert!(timeline.render_cache.is_some());

    timeline.focus_latest();
    assert!(timeline.handle_key(key(KeyCode::PageUp)));
    let after_scroll = timeline.render(dark_theme(), area);

    assert!(timeline.render_cache.is_some());
    assert!(after_scroll.scroll < first.scroll);
}

#[test]
fn timeline_static_render_cache_invalidates_on_new_item() {
    let mut timeline = TimelineState::default();
    for index in 0..20 {
        timeline.push_system(format!("event {index}"));
    }

    render_at(&mut timeline, 80, 8);
    assert!(timeline.render_cache.is_some());

    timeline.push_system("new event");

    assert!(timeline.render_cache.is_none());
    let visible = visible_lines(&mut timeline, 8);
    assert!(visible.iter().any(|line| line.contains("new event")));
}

#[test]
fn composer_redraws_reuse_long_timeline_and_follow_past_u16_rows() {
    let mut timeline = TimelineState::default();
    let history_len = 70_000;
    for index in 0..history_len {
        timeline.push_system(format!("event {index}"));
    }
    let area = Rect::new(0, 3, 90, 12);
    let (first, cached_links) = timeline.render_with_links(dark_theme(), area, 0);
    assert!(first.scroll > usize::from(u16::MAX));
    assert!(
        first
            .text
            .lines
            .iter()
            .any(|line| line_text(line).contains("event 69999"))
    );

    // Each composer edit calls focus_composer. Height can change as the composer wraps.
    for frame in 1..=30 {
        timeline.focus_composer();
        let resized = Rect {
            height: area.height - (frame % 2) as u16,
            ..area
        };
        let (next, links) = timeline.render_with_links(dark_theme(), resized, frame);
        assert!(Arc::ptr_eq(&cached_links, &links));
        assert!(next.scroll >= first.scroll);
        assert!(next.text.lines.len() <= usize::from(area.height) + TIMELINE_OVERSCAN_ROWS);
        assert!(
            timeline
                .hit_rows
                .iter()
                .any(|(_, index)| *index == history_len - 1)
        );
    }
}

#[test]
fn streaming_updates_rebuild_only_the_changed_tail() {
    let mut timeline = TimelineState::default();
    for index in 0..1_000 {
        timeline.push_system(format!("event {index}"));
    }
    timeline.push_assistant_delta("[previous link](https://example.com/previous)", None);
    let active_index = timeline.items.len();
    let now = Instant::now();
    timeline.push_assistant_delta_streaming_at("Starting", Some("commentary".into()), now);
    let area = Rect::new(0, 0, 80, 12);
    timeline.render(dark_theme(), area);
    assert!(timeline.has_streaming_animation());

    timeline.push_assistant_delta_streaming_at(" the rest.", Some("commentary".into()), now);
    assert!(timeline.flush_streaming_animation());
    assert!(!timeline.has_streaming_animation());
    let incremental = timeline.render(dark_theme(), area);
    assert_eq!(
        timeline.render_cache.as_ref().unwrap().rebuilt_from,
        active_index
    );
    assert!(
        incremental
            .text
            .lines
            .iter()
            .any(|line| line_text(line).contains("Starting the rest."))
    );
    let hit_rows = timeline.hit_rows.clone();

    timeline.invalidate_render_cache();
    let rebuilt = timeline.render(dark_theme(), area);
    assert_eq!(incremental.text, rebuilt.text);
    assert_eq!(incremental.scroll, rebuilt.scroll);
    assert_eq!(timeline.hit_rows, hit_rows);
}

#[test]
fn running_tool_animation_does_not_rebuild_old_rows() {
    let mut timeline = TimelineState::default();
    for index in 0..1_000 {
        timeline.push_system(format!("event {index}"));
    }
    record_tool(
        &mut timeline,
        "running",
        "exec_command",
        r#"{"cmd":"cargo test"}"#,
    );
    let area = Rect::new(0, 0, 80, 12);
    timeline.render_with_links(dark_theme(), area, 0);
    timeline.focus_composer();
    timeline.render_with_links(dark_theme(), area, 1);
    assert_eq!(timeline.render_cache.as_ref().unwrap().rebuilt_from, 1_000);
    timeline.record_tool_output_delta("running", "compiling");
    let updated = timeline.render_with_frame(dark_theme(), area, 1);
    assert!(
        updated
            .text
            .lines
            .iter()
            .any(|line| line_text(line).contains("compiling"))
    );
    assert_eq!(timeline.render_cache.as_ref().unwrap().rebuilt_from, 1_000);
}

#[test]
fn long_timeline_virtualization_bounds_mixed_transcript_output() {
    let mut timeline = TimelineState::default();
    for index in 0..250 {
        timeline.push_user(format!("user message {index}"));
        timeline.push_assistant_delta(&format!("assistant message {index}"), None);
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("grep", format!(r#"{{"query":"{index}","path":"src"}}"#)),
        );
    }
    record_tool(
        &mut timeline,
        "call_expand",
        "shell",
        r#"{"command":"printf expanded"}"#,
    );
    timeline.record_tool_completed(
        "call_expand",
        false,
        Some("expanded output\nsecond line".to_string()),
    );
    timeline.set_tool_expanded("call_expand", true);
    record_tool(&mut timeline, "call_diff", "apply_patch", "");
    timeline.record_tool_delta(
        "call_diff",
        "{\"patch\":\"*** Begin Patch\\n*** Update File: src/lib.rs\\n@@\\n-old\\n+new",
    );

    let render = render_at(&mut timeline, 100, 20);
    let lines = render
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();

    assert!(
        render.scroll > 700,
        "scroll should reflect the full transcript height"
    );
    assert!(
        lines.len() <= 36,
        "rendered {} lines instead of a bounded viewport window",
        lines.len()
    );
    assert!(lines.iter().any(|line| line.contains("expanded output")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs") && line.contains("+1") && line.contains("-1"))
    );
}

#[test]
fn right_click_transcript_message_opens_context_menu_regions_near_edges() {
    let mut timeline = TimelineState::default();
    timeline.push_system("copyable message");
    let area = Rect::new(0, 0, 40, 5);
    timeline.render(dark_theme(), area);

    let right_click = mouse_event(MouseEventKind::Down(MouseButton::Right), 39, 0);

    assert!(timeline.handle_mouse(right_click));
    let regions = timeline.interactive_regions(area, "thread-a", "turn-a");
    let menu_regions = regions
        .iter()
        .filter(|region| {
            matches!(
                &region.kind,
                RegionKind::Custom { extension_id, .. }
                    if extension_id == "roder-tui/transcript-context-menu"
            )
        })
        .collect::<Vec<_>>();

    assert!(!menu_regions.is_empty());
    assert!(
        menu_regions
            .iter()
            .all(|region| region.rect.x + region.rect.width <= area.width)
    );
    assert!(menu_regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::Custom { payload, .. }
            if payload["action"] == serde_json::json!("copy")
    )));
    assert!(menu_regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::Custom { payload, .. }
            if payload["action"] == serde_json::json!("jump_to_tool_call")
    )));
}
