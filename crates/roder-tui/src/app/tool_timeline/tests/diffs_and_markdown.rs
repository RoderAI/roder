use super::*;

#[test]
fn keyboard_navigation_expands_selected_tool_output() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "grep",
        r#"{"query":"needle","path":"src"}"#,
    );
    timeline.record_tool_completed("call_1", false, Some("src/lib.rs:1:needle".to_string()));

    timeline.focus_latest();
    assert!(timeline.handle_key(key(KeyCode::Enter)));

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs:1:needle"))
    );
}

#[test]
fn apply_patch_renders_streaming_inline_diff() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_1", "apply_patch", "");
    timeline.record_tool_delta(
        "call_1",
        "{\"patch\":\"*** Begin Patch\\n*** Update File: src/lib.rs\\n@@\\n-let old = call();\\n+let new = format!(\\\\\\\"value\\\\\\\");",
    );

    let render = render_at(&mut timeline, 100, 20);
    let lines = render
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();

    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs") && line.contains("+1") && line.contains("-1"))
    );
    assert!(lines.iter().any(|line| line == "     ⋮"));
    assert!(lines.iter().any(|line| line == "    1 -let old = call();"));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("+let new = format!") && line.contains("value"))
    );

    let theme = dark_theme();
    let removed = render
        .text
        .lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.as_ref() == "old"))
        .expect("removed diff line should be rendered");
    assert!(
        removed
            .spans
            .iter()
            .any(|span| span.content.as_ref() == "old"
                && span.style.fg == Some(theme.text)
                && span.style.bg == Some(theme.diff_removed_bg))
    );
    assert!(
        removed
            .spans
            .iter()
            .any(|span| span.content.as_ref() == "let"
                && span.style.fg == Some(theme.accent)
                && span.style.bg == Some(theme.diff_removed_bg))
    );
    let added = render
        .text
        .lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.as_ref() == "new"))
        .expect("added diff line should be rendered");
    assert!(added.spans.iter().any(|span| span.content.as_ref() == "new"
        && span.style.fg == Some(theme.text)
        && span.style.bg == Some(theme.diff_added_bg)));
    assert!(added.spans.iter().any(|span| {
        span.content.as_ref() == "let"
            && span.style.fg == Some(theme.accent)
            && span.style.bg == Some(theme.diff_added_bg)
    }));
}

#[test]
fn edit_tool_renders_streaming_inline_diff() {
    let mut timeline = TimelineState::default();
    timeline.record_tool_requested("call_1".to_string(), ToolTimelineEntry::new("edit", ""));
    timeline.record_tool_delta(
        "call_1",
        "{\"path\":\"src/lib.rs\",\"old_string\":\"old line\",\"new_string\":\"new line",
    );

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs") && line.contains("+1") && line.contains("-1"))
    );
    assert!(lines.iter().any(|line| line == "    1 -old line"));
    assert!(lines.iter().any(|line| line == "    1 +new line"));
}

#[test]
fn multi_edit_tool_renders_inline_diff() {
    let mut timeline = TimelineState::default();
    timeline.record_tool_requested(
        "call_1".to_string(),
        ToolTimelineEntry::new(
            "multi_edit",
            serde_json::json!({
                "path": "src/lib.rs",
                "edits": [
                    { "old_string": "alpha", "new_string": "beta" },
                    { "old_string": "one\ntwo", "new_string": "three" }
                ]
            })
            .to_string(),
        ),
    );

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs") && line.contains("+2") && line.contains("-3"))
    );
    assert!(lines.iter().any(|line| line == "    1 -alpha"));
    assert!(lines.iter().any(|line| line == "    1 +beta"));
    assert!(lines.iter().any(|line| line == "    2 -one"));
    assert!(lines.iter().any(|line| line == "    3 -two"));
    assert!(lines.iter().any(|line| line == "    2 +three"));
}

#[test]
fn write_file_tool_renders_inline_diff() {
    let mut timeline = TimelineState::default();
    timeline.record_tool_requested(
        "call_1".to_string(),
        ToolTimelineEntry::new(
            "write_file",
            serde_json::json!({
                "path": "src/lib.rs",
                "content": "first\nsecond\n"
            })
            .to_string(),
        ),
    );

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("src/lib.rs") && line.contains("+2") && line.contains("-0"))
    );
    assert!(lines.iter().any(|line| line == "    1 +first"));
    assert!(lines.iter().any(|line| line == "    2 +second"));
}

#[test]
fn large_write_file_preview_clips_above_and_keeps_newest_lines_visible() {
    let content = (1..=120)
        .map(|line| format!("line {line:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut timeline = TimelineState::default();
    timeline.record_tool_requested(
        "call_1".to_string(),
        ToolTimelineEntry::new(
            "write_file",
            serde_json::json!({
                "path": "src/large.rs",
                "content": content,
            })
            .to_string(),
        ),
    );

    let lines = rendered_lines_at(&mut timeline, 100, 120);

    assert!(lines.iter().any(|line| line.contains("src/large.rs")));
    assert!(lines.iter().any(|line| line.contains("clipped above")));
    assert!(!lines.iter().any(|line| line.contains("+line 001")));
    assert!(!lines.iter().any(|line| line.contains("+line 020")));
    assert!(lines.iter().any(|line| line.contains("+line 120")));
}

#[test]
fn commentary_phase_deltas_render_as_plain_assistant_text() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta("I will inspect first.", Some("commentary".to_string()));
    timeline.push_assistant_delta(" Then run tests.", Some("commentary".to_string()));
    timeline.push_assistant_delta("Done.", Some("final_answer".to_string()));

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line == "I will inspect first. Then run tests.")
    );
    assert!(!lines.iter().any(|line| line.contains("Commentary:")));
    assert!(lines.iter().any(|line| line == "Done."));
}

#[test]
fn commentary_phase_deltas_render_with_white_text_on_dark_backgrounds() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta("I will inspect first.", Some("commentary".to_string()));
    timeline.push_assistant_delta("Done.", Some("final_answer".to_string()));

    let theme = dark_theme();
    let render = timeline.render(theme, Rect::new(0, 0, 100, 20));
    let commentary_span = render
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.as_ref() == "I will inspect first.")
        .expect("commentary span should render");
    let final_span = render
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.as_ref() == "Done.")
        .expect("final answer span should render");

    assert_eq!(theme.commentary, Color::Indexed(15));
    assert_eq!(commentary_span.style.fg, Some(theme.commentary));
    assert_eq!(final_span.style.fg, Some(theme.text));
}

#[test]
fn tools_render_after_commentary_phase_messages() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta("I will inspect first.", Some("commentary".to_string()));
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );

    let lines = rendered_lines(&mut timeline);
    let commentary_row = lines
        .iter()
        .position(|line| line == "I will inspect first.")
        .expect("commentary row should render");
    let tool_row = lines
        .iter()
        .position(|line| line.contains("Read File") && line.contains("README.md"))
        .expect("tool row should render");

    assert_eq!(tool_row, commentary_row + 1);
}

#[test]
fn final_assistant_messages_render_markdown() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta(
        "# Result\n\n- **Fast** path with `code`\n1. _Slow_ path\n```rust\nlet x = 1;\n```",
        Some("final_answer".to_string()),
    );

    let render = render_at(&mut timeline, 100, 20);
    let lines = render
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();

    assert!(lines.iter().any(|line| line == "Result"));
    assert!(lines.iter().any(|line| line.is_empty()));
    assert!(lines.iter().any(|line| line == "- Fast path with code"));
    assert!(lines.iter().any(|line| line == "1. Slow path"));
    assert!(lines.iter().any(|line| line == "    let x = 1;"));
    assert!(!lines.iter().any(|line| line.contains("**")));
    assert!(!lines.iter().any(|line| line.contains('`')));

    let heading = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.as_ref() == "Result")
        })
        .expect("heading should be rendered");
    assert!(
        heading
            .spans
            .iter()
            .any(|span| span.content.as_ref() == "Result"
                && span.style.add_modifier.contains(Modifier::BOLD))
    );
}

#[test]
fn assistant_markdown_tables_render_as_aligned_columns() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta(
        "Scores:\n\n| Name | Score |\n| --- | ---: |\n| Ada | 10 |\n| Grace | 7 |\n",
        Some("final_answer".to_string()),
    );

    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains('│') && line.contains("Ada") && line.contains("10")),
        "table cells should share a row, got {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains('┼')),
        "table should draw a header rule, got {lines:?}"
    );
    assert!(
        lines.iter().all(|line| !line.contains("|---")),
        "delimiter row should not be shown raw, got {lines:?}"
    );
}

#[test]
fn assistant_markdown_links_render_as_underlined_labels() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta(
        "Read [the guide](https://example.com/guide) and `not [a](https://skip.test) link`.",
        Some("final_answer".to_string()),
    );

    let render = render_at(&mut timeline, 120, 8);
    let line = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.as_ref() == "the guide")
        })
        .expect("link label should render");
    let visible = line_text(line);
    assert!(visible.contains("Read the guide"));
    assert!(!visible.contains("https://example.com/guide"));
    assert!(visible.contains("not [a](https://skip.test) link"));
    let label = line
        .spans
        .iter()
        .find(|span| span.content.as_ref() == "the guide")
        .expect("label span");
    assert!(label.style.add_modifier.contains(Modifier::UNDERLINED));
    assert_eq!(label.style.fg, Some(Color::Indexed(212)));

    timeline.render(dark_theme(), Rect::new(0, 2, 120, 8));
    let regions = timeline.interactive_regions(Rect::new(0, 2, 120, 8), "thread-a", "turn-a");
    assert!(regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::Url(url) if url == "https://example.com/guide"
    )));
    assert!(!regions.iter().any(|region| matches!(
        &region.kind,
        RegionKind::Url(url) if url == "https://skip.test"
    )));
}

#[test]
fn long_message_folding_is_disabled_by_default() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta(
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten",
        None,
    );
    timeline.render(dark_theme(), Rect::new(0, 2, 80, 12));

    let unfolded = rendered_lines(&mut timeline);
    assert!(!unfolded.iter().any(|line| line.contains("2 more lines")));
    assert!(unfolded.iter().any(|line| line.contains("nine")));

    assert_eq!(timeline.selected, None);
}

#[test]
fn long_message_folding_can_be_enabled() {
    let mut timeline = TimelineState::new(
        ScrollSettings::default(),
        TimelineSettings {
            message_folding: true,
            ..TimelineSettings::default()
        },
    );
    timeline.push_assistant_delta(
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten",
        None,
    );

    let collapsed = rendered_lines(&mut timeline);

    assert!(collapsed.iter().any(|line| line.contains("2 more lines")));
    assert!(!collapsed.iter().any(|line| line.contains("nine")));

    timeline.render(dark_theme(), Rect::new(0, 2, 80, 12));
    let click = left_click(2, 2);
    assert!(timeline.handle_mouse(click));

    let expanded = rendered_lines(&mut timeline);
    assert!(expanded.iter().any(|line| line.contains("nine")));
    assert!(!expanded.iter().any(|line| line.contains("more lines")));
}

#[test]
fn user_prompt_continuation_lines_keep_prompt_width() {
    let mut timeline = TimelineState::default();
    timeline.push_user("first\nsecond");

    // Rows: [0] blank top, [1] "▌ ❯ first", [2] "▌   second", [3] blank bottom.
    let rows = render_at(&mut timeline, 40, 10)
        .text
        .lines
        .iter()
        .skip(1)
        .take(2)
        .map(line_text)
        .collect::<Vec<_>>();

    assert_eq!(rows[0].trim_end(), "▌ ❯ first");
    assert_eq!(rows[1].trim_end(), "▌   second");
    assert!(rows.iter().all(|row| row.chars().count() == 40));
}

#[test]
fn user_prompt_long_line_wraps_instead_of_truncating() {
    let mut timeline = TimelineState::default();
    timeline.push_user("the quick brown fox jumps over the lazy dog and keeps running");

    let rows = render_at(&mut timeline, 40, 10)
        .text
        .lines
        .iter()
        .skip(1)
        .take_while(|line| {
            line.spans
                .iter()
                .any(|span| span.style.bg == Some(dark_theme().user_message_bg))
        })
        .map(line_text)
        .collect::<Vec<_>>();

    assert!(rows.len() >= 2, "long message should wrap to multiple rows");
    assert!(
        rows.iter().all(|row| row.chars().count() == 40),
        "each wrapped row should fill the terminal width"
    );
    let combined: String = rows.iter().map(|r| r.trim()).collect::<Vec<_>>().join(" ");
    assert!(
        !combined.contains("..."),
        "text should wrap, not truncate with ..."
    );
    assert!(
        combined.contains("lazy dog"),
        "wrapped content should contain full message"
    );
}
