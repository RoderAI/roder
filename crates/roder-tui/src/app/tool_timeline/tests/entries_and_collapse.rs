use super::*;

#[test]
fn completed_work_folds_only_successes_and_keeps_tool_details_accessible() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "one", "shell", r#"{"command":"echo one"}"#);
    timeline.record_tool_completed("one", false, Some("output".into()));
    timeline.push_assistant_delta_immediate("Checking.", Some("commentary".into()));
    record_tool(&mut timeline, "two", "edit", r#"{"path":"example.rs"}"#);
    timeline.record_tool_completed("two", false, None);
    record_tool(
        &mut timeline,
        "bad",
        "read_file",
        r#"{"path":"missing.rs"}"#,
    );
    timeline.record_tool_completed("bad", true, None);
    timeline.push_assistant_delta_immediate("Finished.", Some("final_answer".into()));
    assert!(!rendered_lines(&mut timeline).join("\n").contains("Worked"));
    timeline.focus_latest();
    timeline.handle_key(key(KeyCode::Up));
    assert_eq!(timeline.selected, Some(2));
    timeline.push_turn_completed(TurnCompletedSummary {
        wall_elapsed: Some(Duration::from_secs(125)),
        elapsed: Duration::from_secs(80),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_tokens: None,
        thread_tokens: 0,
    });

    let text = rendered_lines(&mut timeline).join("\n");
    assert!(text.contains("▸ Worked for 2 min 5 sec · 1 command · 1 edit"));
    assert!(text.contains("Checking.") && text.contains("Finished."));
    assert!(text.contains("missing.rs"));
    assert_eq!(timeline.selectable_indices(), vec![work_row(0), 3]);
    assert_eq!(timeline.selected, Some(work_row(0)));
    timeline.handle_key(key(KeyCode::Enter));
    assert!(
        rendered_lines(&mut timeline)
            .join("\n")
            .contains("▾ Worked")
    );
    assert_eq!(timeline.selectable_indices(), vec![work_row(0), 0, 2, 3]);
    timeline.handle_key(key(KeyCode::Down));
    timeline.handle_key(key(KeyCode::Enter));
    assert_eq!(
        timeline.take_requested_detail().unwrap().tool_id.as_deref(),
        Some("one")
    );
}

#[test]
fn restored_work_expands_one_turn_at_a_time_and_survives_prepend() {
    let mut timeline = TimelineState::default();
    for turn in ["first", "second"] {
        timeline.push_user(turn);
        record_read_files(&mut timeline, turn, turn, 8);
        for index in 0..8 {
            timeline.record_tool_completed(&format!("{turn}_{index}"), false, None);
        }
        timeline.restore_assistant(
            "Done".into(),
            None,
            Some(NativeCompletedReply {
                saved_turn: Some(Arc::from(turn)),
                elapsed: None,
            }),
        );
    }
    let text = rendered_lines_at(&mut timeline, 100, 50).join("\n");
    assert_eq!(text.matches("▸ Worked · 8 tool calls").count(), 2);
    let row = timeline
        .hit_rows
        .iter()
        .find(|(_, index)| *index == work_row(1))
        .unwrap()
        .0;
    assert!(timeline.handle_mouse(left_click(2, row)));
    let text = rendered_lines_at(&mut timeline, 100, 50).join("\n");
    assert!(text.contains("first-0.rs") && text.contains("first-7.rs"));
    assert!(!text.contains("second-7.rs"));
    timeline.prepend_history(vec![
        roder_protocol::Item::Reasoning {
            id: "older".into(),
            content: vec!["Earlier heading".into()],
            summary: Vec::new(),
            status: None,
        }
        .into(),
    ]);
    assert_eq!(timeline.selected, Some(work_row(2)));
    timeline.handle_key(key(KeyCode::Enter));
    assert_eq!(
        rendered_lines_at(&mut timeline, 100, 50)
            .join("\n")
            .matches("▸ Worked")
            .count(),
        2
    );
}

#[test]
fn live_overflow_cannot_hide_a_late_failure() {
    let mut timeline = TimelineState::default();
    record_read_files(&mut timeline, "tool", "read", 10);
    assert!(
        !rendered_lines(&mut timeline)
            .join("\n")
            .contains("read-0.rs")
    );
    timeline.record_tool_completed("tool_0", true, None);
    assert!(
        rendered_lines(&mut timeline)
            .join("\n")
            .contains("read-0.rs")
    );
}

#[test]
fn compaction_updates_a_single_narrow_divider() {
    let mut timeline = TimelineState::default();
    timeline.start_compaction("Compacting context...".into());
    rendered_lines_at(&mut timeline, 30, 20);
    timeline.finish_compaction("Context compacted: 80K to 20K tokens.".into());
    let lines = rendered_lines_at(&mut timeline, 30, 20);
    let rows: Vec<_> = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].contains("── Context compacted"));
    assert_eq!(rows[0].chars().count(), 30);
}

#[test]
fn native_transcript_skips_terminal_notices_but_keeps_warnings_and_errors() {
    let mut timeline = TimelineState::default();
    timeline.push_terminal_notice("resumed thread abc with 3 saved items.");
    timeline.push_terminal_notice("switched model to mock with reasoning ultra.");
    timeline.push_terminal_notice("switched model to mock with reasoning medium.");
    timeline.push_system("Recovery warning");
    timeline.push_error("model/select failed");
    let native = timeline.native_messages(dark_theme());
    assert_eq!(native.len(), 2);
    assert_eq!(native[0].text, "Recovery warning");
    assert_eq!(native[1].text, "model/select failed");
    let terminal = rendered_lines(&mut timeline).join("\n");
    assert!(terminal.contains("resumed thread abc"));
    assert!(terminal.contains("reasoning ultra"));
    assert!(terminal.contains("reasoning medium"));
}

#[test]
fn native_transcript_skips_thinking_between_tools_and_preserves_assistant_text() {
    let mut timeline = TimelineState::default();
    timeline.prepend_history(vec![
        roder_protocol::Item::Reasoning {
            id: "earlier".into(),
            content: vec!["Earlier heading".into()],
            summary: Vec::new(),
            status: None,
        }
        .into(),
    ]);
    record_tool(&mut timeline, "one", "read_file", "{}");
    timeline.push_reasoning_delta("**Checking paths**\n\nComparing folders.");
    record_tool(&mut timeline, "two", "read_file", "{}");
    timeline.push_assistant_delta_immediate("Reasoning is a normal word.", None);

    let rows = timeline.native_messages(dark_theme());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].tools.len(), 2);
    assert_eq!(rows[0].tools[0].id, "one");
    assert_eq!(rows[0].tools[1].id, "two");
    assert_eq!(rows[1].role, "Roder");
    assert_eq!(rows[1].text, "Reasoning is a normal word.");
    assert_eq!(
        timeline.latest_reasoning_heading().as_deref(),
        Some("Checking paths")
    );
    assert!(
        rendered_lines(&mut timeline)
            .iter()
            .any(|line| line.contains("Comparing folders."))
    );
}

#[test]
fn native_group_preserves_each_integration_action_and_input_in_order() {
    let input = r#"{"ref":"main"}"#;
    let cases = [
        ("mcp__github__fetch_commit", "GitHub", "Fetch commit"),
        ("mcp__codex_apps__github_search", "GitHub", "Search"),
        ("mcp__google_drive__find", "Google Drive", "Find"),
        ("mcp__gitlab__repo/read_file", "GitLab", "Repo read file"),
        ("mcp__github__repo.grep", "GitHub", "Repo grep"),
    ];
    let mut timeline = TimelineState::default();
    for (name, _, _) in cases {
        record_tool(&mut timeline, name, name, input);
    }
    let native = timeline.native_messages(dark_theme());
    assert_eq!(native.len(), 1);
    assert_eq!(native[0].tools.len(), cases.len());
    for (tool, (name, provider, action)) in native[0].tools.iter().zip(cases) {
        assert_eq!(tool.id, name);
        assert_eq!(tool.integration_name(), Some(provider));
        assert_eq!(tool.subject, action);
        assert_eq!(tool.input, input);
    }
}

#[test]
fn native_media_summary_counts_images_and_preserves_raw_output() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "generation", "media_generate_image", "{}");
    assert_eq!(
        timeline.native_messages(dark_theme())[0].tools[0].title,
        "Generating image…"
    );
    let output = r#"{"artifacts":[{"store_path":"/first.png"},{"store_path":"/second.png"}]}"#;
    timeline.record_tool_completed("generation", false, Some(output.to_owned()));
    let native = timeline.native_messages(dark_theme());
    assert_eq!(native[0].images.len(), 2);
    assert_eq!(native[0].tools[0].title, "Generated 2 images");
    assert_eq!(native[0].tools[0].output, output);
}

#[test]
fn generated_images_stay_visible_when_a_finished_turn_folds_its_tools() {
    let mut timeline = TimelineState::default();
    timeline.push_user("draw a cat");
    for index in 0..5 {
        let id = format!("read-{index}");
        record_tool(&mut timeline, &id, "read_file", r#"{"path":"a.rs"}"#);
        timeline.record_tool_completed(&id, false, Some("ok".into()));
    }
    record_tool(&mut timeline, "image", "media_generate_image", "{}");
    timeline.record_tool_completed(
        "image",
        false,
        Some(r#"{"artifacts":[{"store_path":"/cat.png"}]}"#.into()),
    );
    // Later tools would normally push the image into the "more" row.
    for index in 5..12 {
        let id = format!("read-{index}");
        record_tool(&mut timeline, &id, "read_file", r#"{"path":"a.rs"}"#);
        timeline.record_tool_completed(&id, false, Some("ok".into()));
    }
    let shows_image = |timeline: &mut TimelineState| {
        rendered_lines(timeline)
            .iter()
            .any(|line| line.contains("/cat.png"))
    };
    assert!(shows_image(&mut timeline));

    timeline.push_turn_completed(TurnCompletedSummary {
        wall_elapsed: Some(Duration::from_secs(125)),
        elapsed: Duration::from_secs(80),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_tokens: None,
        thread_tokens: 0,
    });
    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line.contains("/cat.png")));
    assert!(!lines.iter().any(|line| line.contains("a.rs")), "{lines:?}");
}

#[test]
fn a_viewed_video_stays_visible_and_is_not_sent_to_the_native_window() {
    let mut timeline = TimelineState::default();
    timeline.set_image_origin(ImageOrigin::local("/".into()));
    timeline.push_user("show me the clip");
    record_tool(
        &mut timeline,
        "video",
        "view_image",
        r#"{"path":"/clip.mp4"}"#,
    );
    timeline.record_tool_completed("video", false, Some("ok".into()));
    for index in 0..5 {
        let id = format!("read-{index}");
        record_tool(&mut timeline, &id, "read_file", r#"{"path":"a.rs"}"#);
        timeline.record_tool_completed(&id, false, Some("ok".into()));
    }
    let native = timeline.native_messages(dark_theme());
    assert!(native.iter().all(|message| message.images.is_empty()));
    let (shown, folded) = ("  video (", "a.rs");
    timeline.push_turn_completed(TurnCompletedSummary {
        wall_elapsed: Some(Duration::from_secs(1)),
        elapsed: Duration::from_secs(1),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_tokens: None,
        thread_tokens: 0,
    });
    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line.contains(shown)), "{lines:?}");
    assert!(!lines.iter().any(|line| line.contains(folded)), "{lines:?}");
}

#[test]
fn tool_entry_formats_title_and_arguments() {
    let entry = ToolTimelineEntry::new(
        "grep",
        r##"{"pattern":"^#|name =|description","path":"README.md"}"##,
    );

    assert_eq!(
        entry.label(),
        r#"Grep: README.md pattern: "^#|name =|description""#
    );
}

#[test]
fn hosted_web_search_tool_entry_shows_query() {
    let entry = ToolTimelineEntry::new(
        "web_search",
        r#"{"action":"search","query":"pandelis zembashis"}"#,
    );

    assert_eq!(
        entry.label(),
        "Web Search: query: \"pandelis zembashis\" action: search"
    );
}

#[test]
fn agent_swarm_running_row_shows_live_progress_then_final_grid() {
    use roder_api::subagents::AgentSwarmProgressSnapshot;

    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "swarm_1",
        "agent_swarm",
        r#"{"description":"x"}"#,
    );

    // A live progress tick while running renders a "N/total done" line.
    timeline.record_agent_swarm_progress(
        "swarm_1",
        AgentSwarmProgressSnapshot {
            total: 3,
            completed: 1,
            failed: 0,
            aborted: 0,
        },
    );
    let lines = rendered_lines(&mut timeline);
    assert!(
        lines.iter().any(|line| line.contains("swarm: 1/3 done")),
        "running swarm should show live progress; got {lines:?}"
    );

    // Once the final <agent_swarm_result> arrives, the grid summary replaces the
    // live tick.
    timeline.record_tool_completed(
        "swarm_1",
        false,
        Some(
            "<agent_swarm_result>\n<summary>completed: 3</summary>\n<subagent item=\"a\" outcome=\"completed\">ok</subagent>\n</agent_swarm_result>"
                .to_string(),
        ),
    );
    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("swarm: completed: 3")),
        "completed swarm should show the result summary; got {lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("/3 done")),
        "the live tick should be gone once the result arrives; got {lines:?}"
    );
}

#[test]
fn timeline_updates_tool_rows_in_place() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );
    timeline.record_tool_completed("call_1", false, Some("contents".to_string()));

    let lines = rendered_lines_at(&mut timeline, 100, 120);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Read File") && line.contains("README.md"))
    );
    assert_eq!(
        timeline
            .items
            .iter()
            .filter(|item| matches!(item.kind, TimelineItemKind::Tool(_)))
            .count(),
        1
    );
}

#[test]
fn tool_rows_do_not_render_a_left_gutter() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "grep",
        r#"{"query":"timeline","path":"."}"#,
    );

    let lines = rendered_lines(&mut timeline);
    let row = lines
        .iter()
        .find(|line| line.contains("Grep") && line.contains("timeline"))
        .expect("tool row should be rendered");
    assert!(!row.starts_with("│"));
    assert!(!row.starts_with("  │"));
}

#[test]
fn user_prompts_render_as_full_width_widget() {
    let mut timeline = TimelineState::default();
    timeline.push_user("what does this repo do?");

    let theme = dark_theme();
    let render = timeline.render(theme, Rect::new(0, 0, 64, 10));
    let rows = render
        .text
        .lines
        .iter()
        .filter(|line| {
            line.spans
                .iter()
                .any(|span| span.style.bg == Some(theme.user_message_bg))
        })
        .collect::<Vec<_>>();

    assert_eq!(rows.len(), 3, "top padding, content row, bottom padding");
    for row in &rows {
        let text = line_text(row);
        assert_eq!(text.chars().count(), 64);
        assert!(text.starts_with("▌"));
        assert!(row.spans.iter().all(|span| {
            span.style.bg == Some(theme.user_message_bg)
                || span.style.bg == Some(theme.selection_bg)
        }));
        assert_eq!(row.spans[0].style.fg, Some(theme.accent));
    }

    let text = rows[1]
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>();

    assert!(text.starts_with("▌ ❯ what does this repo do?"));
}

#[test]
fn entrypoint_hints_render_as_compact_timeline_rows() {
    let mut timeline = TimelineState::default();
    timeline.push_system(
        "Likely entry points:\n\
1. docs/roder-plan-review-hunk-tracker.md - path matches `view`\n\
2. crates/roder-tui/src/app/tool_timeline/preview.rs - path matches `timeline`\n\
3. crates/roder-core/src/plan_review.rs - path matches `view`",
    );

    let lines = rendered_lines(&mut timeline);

    assert!(
        lines
            .iter()
            .any(|line| line.contains("Likely entry points (3)"))
    );
    assert!(lines.iter().any(|line| {
        line.contains("1.")
            && line.contains("docs/roder-plan-review-hunk-tracker.md")
            && line.contains("path matches `view`")
    }));
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("Likely entry points:"))
    );
}

#[test]
fn entrypoint_hints_in_user_blocks_skip_prompt_prefix() {
    let mut timeline = TimelineState::default();
    timeline.push_user(
        "Likely entry points:\n\
1. crates/roder-tui/src/app/tool_timeline/preview.rs - path matches `timeline`",
    );

    let lines = rendered_lines(&mut timeline);
    let header = lines
        .iter()
        .find(|line| line.contains("Likely entry points"))
        .expect("entrypoint header should render");

    assert!(header.contains("⌖"));
    assert!(!header.contains("❯"));
}

#[test]
fn consecutive_tool_rows_stay_compact() {
    let mut timeline = TimelineState::default();
    record_tool(&mut timeline, "call_1", "list_files", "");
    record_tool(
        &mut timeline,
        "call_2",
        "grep",
        r#"{"query":"repo","path":"."}"#,
    );

    let lines = rendered_lines(&mut timeline);
    let list_row = lines
        .iter()
        .position(|line| line.contains("List Files"))
        .expect("list row should be rendered");
    let grep_row = lines
        .iter()
        .position(|line| line.contains("Grep") && line.contains("repo"))
        .expect("grep row should be rendered");

    assert_eq!(grep_row, list_row + 1);
}

#[test]
fn timeline_collapses_older_tools_behind_more_tools_row() {
    let mut timeline = TimelineState::default();
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"file-{index}.rs"}}"#)),
        );
    }

    let lines = rendered_lines(&mut timeline);

    assert!(lines.iter().any(|line| line.contains("› 2 more")));
    assert!(!lines.iter().any(|line| line.contains("file-0.rs")));
    assert!(!lines.iter().any(|line| line.contains("file-1.rs")));
    assert!(lines.iter().any(|line| line.contains("file-2.rs")));
    assert!(lines.iter().any(|line| line.contains("file-7.rs")));
}

#[test]
fn timeline_collapses_tools_between_assistant_message_groups() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta("First commentary.", Some("commentary".to_string()));
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("first_call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"first-{index}.rs"}}"#)),
        );
    }
    timeline.push_assistant_delta("Second commentary.", Some("commentary".to_string()));
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("second_call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"second-{index}.rs"}}"#)),
        );
    }

    let lines = rendered_lines(&mut timeline);
    let first_commentary_row = lines
        .iter()
        .position(|line| line == "First commentary.")
        .expect("first commentary should render");
    let second_commentary_row = lines
        .iter()
        .position(|line| line == "Second commentary.")
        .expect("second commentary should render");
    let more_rows = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.contains("› 2 more").then_some(index))
        .collect::<Vec<_>>();

    assert_eq!(more_rows.len(), 2);
    assert!(more_rows[0] > first_commentary_row);
    assert!(more_rows[0] < second_commentary_row);
    assert!(more_rows[1] > second_commentary_row);
    assert!(!lines.iter().any(|line| line.contains("first-0.rs")));
    assert!(!lines.iter().any(|line| line.contains("first-1.rs")));
    assert!(lines.iter().any(|line| line.contains("first-2.rs")));
    assert!(!lines.iter().any(|line| line.contains("second-0.rs")));
    assert!(!lines.iter().any(|line| line.contains("second-1.rs")));
    assert!(lines.iter().any(|line| line.contains("second-2.rs")));
}

#[test]
fn clicking_more_tools_row_reveals_all_tools() {
    let mut timeline = TimelineState::default();
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"file-{index}.rs"}}"#)),
        );
    }
    render_at(&mut timeline, 100, 20);

    let click = left_click(3, 0);

    assert!(timeline.handle_mouse(click));
    let lines = rendered_lines(&mut timeline);
    assert!(!lines.iter().any(|line| line.contains("› 2 more")));
    assert!(lines.iter().any(|line| line.contains("file-0.rs")));
    assert!(lines.iter().any(|line| line.contains("file-7.rs")));
}

#[test]
fn clicking_assistant_response_does_not_select_or_highlight_it() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta("final answer", None);
    let theme = dark_theme();
    let area = Rect::new(0, 2, 100, 10);
    timeline.render(theme, area);

    let click = left_click(2, 2);

    assert!(!timeline.handle_mouse(click));
    assert_eq!(timeline.selected, None);

    let render = timeline.render(theme, area);
    let response = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("final answer"))
        })
        .expect("assistant response should render");
    assert!(
        response
            .spans
            .iter()
            .all(|span| span.style.bg != Some(theme.selection_bg))
    );
}

#[test]
fn clicking_reasoning_response_does_not_select_or_highlight_it() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("working through it");
    let theme = dark_theme();
    let area = Rect::new(0, 2, 100, 10);
    timeline.render(theme, area);

    let click = left_click(2, 2);

    assert!(!timeline.handle_mouse(click));
    assert_eq!(timeline.selected, None);

    let render = timeline.render(theme, area);
    let response = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("working through it"))
        })
        .expect("reasoning response should render");
    assert!(
        response
            .spans
            .iter()
            .all(|span| span.style.bg != Some(theme.selection_bg))
    );
}

#[test]
fn more_tools_row_matches_collapsed_tool_header_style() {
    let mut timeline = TimelineState::default();
    for index in 0..8 {
        timeline.record_tool_requested(
            format!("call_{index}"),
            ToolTimelineEntry::new("read_file", format!(r#"{{"path":"file-{index}.rs"}}"#)),
        );
    }

    let render = render_at(&mut timeline, 80, 20);
    let row = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("› 2 more"))
        })
        .expect("more tools row should render");
    let text = line_text(row);

    assert_eq!(text.trim_end(), "  › 2 more");
    assert_eq!(text.chars().count(), 80);
    assert!(row.spans.iter().all(|span| span.style.bg.is_none()));
}

#[test]
fn running_tool_marker_fades_with_animation_frame() {
    let mut timeline = TimelineState::default();
    record_tool(
        &mut timeline,
        "call_1",
        "grep",
        r#"{"query":"repo","path":"."}"#,
    );

    let first = timeline.render_with_frame(dark_theme(), Rect::new(0, 0, 100, 10), 0);
    let second = timeline.render_with_frame(dark_theme(), Rect::new(0, 0, 100, 10), 3);
    let first_marker = first
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.contains('↻'))
        .expect("running marker should render");
    let second_marker = second
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.contains('↻'))
        .expect("running marker should render");

    assert_ne!(first_marker.style.fg, second_marker.style.fg);
    assert_eq!(first_marker.style.bg, None);
    assert_eq!(second_marker.style.bg, None);
}
