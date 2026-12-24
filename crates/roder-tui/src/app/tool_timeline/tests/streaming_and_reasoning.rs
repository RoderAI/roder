use super::*;
use ratatui::{
    buffer::Buffer,
    widgets::{Paragraph, Widget, Wrap},
};

#[test]
fn streaming_assistant_delta_buffers_then_reveals() {
    let mut timeline = TimelineState::default();
    let start = Instant::now();
    timeline.push_assistant_delta_streaming_at("hello", None, start);

    let initial = render_at(&mut timeline, 80, 8);
    let initial_text = initial
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(!initial_text.contains("hello"));
    assert!(timeline.has_streaming_animation());

    assert!(timeline.tick_streaming_animation(start + Duration::from_millis(700), 80));
    let rendered = render_at(&mut timeline, 80, 8);
    let text = rendered
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(text.contains("hello"));
}

#[test]
fn streaming_commentary_delta_uses_commentary_text() {
    let mut timeline = TimelineState::default();
    let start = Instant::now();
    timeline.push_assistant_delta_streaming_at(
        "I will inspect first.",
        Some("commentary".to_string()),
        start,
    );

    assert!(timeline.tick_streaming_animation(start + Duration::from_millis(700), 80));
    let theme = dark_theme();
    let rendered = timeline.render(theme, Rect::new(0, 0, 80, 8));
    let colors = rendered
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .filter_map(|span| span.style.fg)
        .collect::<Vec<_>>();

    assert!(colors.contains(&theme.commentary));
}

#[test]
fn streaming_assistant_flushes_before_tool_rows() {
    let mut timeline = TimelineState::default();
    timeline.push_assistant_delta_streaming_at("I will inspect first.", None, Instant::now());
    record_tool(
        &mut timeline,
        "call_1",
        "read_file",
        r#"{"path":"README.md"}"#,
    );

    let lines = rendered_lines(&mut timeline);
    assert!(lines.iter().any(|line| line == "I will inspect first."));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Read File") && line.contains("README.md"))
    );
    // The text is all there, and its color settles on its own.
    timeline.tick_streaming_animation(Instant::now() + Duration::from_secs(5), 80);
    assert!(!timeline.has_streaming_animation());
}

#[test]
fn streaming_reasoning_delta_buffers_then_reveals() {
    let mut timeline = TimelineState::default();
    let start = Instant::now();
    timeline.push_reasoning_delta_streaming_at_for_test("thinking through it", start);

    let initial = render_at(&mut timeline, 80, 8);
    let initial_text = initial
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(!initial_text.contains("thinking through it"));
    assert!(timeline.has_streaming_animation());

    assert!(timeline.tick_streaming_animation(start + Duration::from_millis(700), 80));
    let theme = dark_theme();
    let rendered = timeline.render(theme, Rect::new(0, 0, 80, 8));
    let text = rendered
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(text.contains("thinking through it"));
}

#[test]
fn applying_minimal_theme_removes_thinking_lines_from_timeline() {
    // Headline RFC demo: `.timeline-thinking { display: none; }` removes the
    // chain-of-thought block. We build the same transcript twice: once with
    // the baseline theme, once with minimal.css applied. The thinking line
    // exists in the first, vanishes in the second.
    let mut timeline = TimelineState::default();
    timeline.push_user("hello");
    timeline.push_reasoning_delta("I am pondering.");
    timeline.push_assistant_delta("hi", Some("final_answer".to_string()));

    let baseline = dark_theme();
    let baseline_lines = timeline
        .render(baseline, Rect::new(0, 0, 100, 20))
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();
    assert!(baseline_lines.iter().any(|l| l.contains("I am pondering")));

    let mut themed = baseline;
    themed.hide_thinking = true;
    let themed_lines = timeline
        .render(themed, Rect::new(0, 0, 100, 20))
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();
    assert!(!themed_lines.iter().any(|l| l.contains("I am pondering")));
    assert!(themed_lines.iter().any(|l| l.contains("hi")));
}

#[test]
fn loading_minimal_theme_from_disk_flips_hide_thinking() {
    use crate::theme::overrides::ThemeOverrides;
    let css = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("themes")
            .join("minimal.css"),
    )
    .expect("minimal.css should exist");
    let overrides = ThemeOverrides::from_css(&css).expect("parse");
    assert!(overrides.hides("timeline-thinking"));
}

#[test]
fn reasoning_deltas_render_live_as_thinking() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("The user is asking for ");
    timeline.push_reasoning_delta("visible thinking tokens.");
    timeline.push_assistant_delta("Done.", Some("final_answer".to_string()));

    let theme = dark_theme();
    let render = timeline.render(theme, Rect::new(0, 0, 100, 20));
    let lines = render
        .text
        .lines
        .iter()
        .map(|line| line_text(line))
        .collect::<Vec<_>>();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("The user is asking for visible thinking tokens."))
    );
    assert!(lines.iter().any(|line| line == "Done."));

    let reasoning_span = render
        .text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.as_ref() == "The user is asking for visible thinking tokens.")
        .expect("reasoning span should render");
    assert_eq!(reasoning_span.style.fg, Some(theme.thinking));
    assert_eq!(reasoning_span.style.bg, Some(theme.user_message_bg));
    assert!(reasoning_span.style.add_modifier.contains(Modifier::ITALIC));

    let reasoning_row = render
        .text
        .lines
        .iter()
        .find(|line| {
            line.spans.iter().any(|span| {
                span.content.as_ref() == "The user is asking for visible thinking tokens."
            })
        })
        .expect("reasoning row should render");
    let row_text = line_text(reasoning_row);
    assert_eq!(row_text.chars().count(), 100);
    assert!(row_text.starts_with("▌   The user is asking"));
    assert_eq!(reasoning_row.spans[0].style.fg, Some(theme.thinking));
    assert_eq!(reasoning_row.spans[0].style.bg, Some(theme.user_message_bg));
}

#[test]
fn reasoning_blocks_are_separated_by_blank_line_when_resumed() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("First thought.\n\nSecond thought.");

    let lines = rendered_lines(&mut timeline);
    let first_index = lines
        .iter()
        .position(|line| line.contains("First thought."))
        .expect("first reasoning block should render");
    let second_index = lines
        .iter()
        .position(|line| line.contains("Second thought."))
        .expect("second reasoning block should render");

    assert!(
        lines[first_index + 1]
            .trim_start_matches('▌')
            .trim()
            .is_empty()
    );
    assert_eq!(second_index, first_index + 2);
}

#[test]
fn reasoning_deltas_within_same_block_remain_adjacent() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("First chunk. ");
    timeline.push_reasoning_delta("Continued chunk.");

    let lines = rendered_lines(&mut timeline);
    let thought_index = lines
        .iter()
        .position(|line| line.contains("First chunk. Continued chunk."))
        .expect("single reasoning block should render on one line");
    assert!(
        !lines
            .iter()
            .skip(1)
            .take(thought_index)
            .any(|line| line.trim_start_matches('▌').trim().is_empty())
    );
}

#[test]
fn reasoning_heading_moves_to_working_status_and_is_removed_from_timeline() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta(
        "**Inspecting Code Modifications**\n\nI need to inspect the app.rs file.",
    );

    assert_eq!(
        timeline.latest_reasoning_heading().as_deref(),
        Some("Inspecting Code Modifications")
    );
    let lines = rendered_lines(&mut timeline);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("I need to inspect the app.rs file."))
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("Inspecting Code Modifications"))
    );
}

#[test]
fn timeline_only_renders_the_most_recent_reasoning_block() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("first hidden thought");
    timeline.push_assistant_delta("partial", Some("commentary".to_string()));
    timeline.push_reasoning_delta("second visible thought");

    let lines = rendered_lines(&mut timeline);
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("first hidden thought"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("second visible thought"))
    );
}

#[test]
fn turn_completed_renders_right_aligned_usage_summary() {
    let mut timeline = TimelineState::default();
    timeline.push_turn_completed(TurnCompletedSummary {
        wall_elapsed: None,
        elapsed: Duration::from_millis(1234),
        input_tokens: 46_694,
        output_tokens: 1_240,
        reasoning_tokens: Some(512),
        thread_tokens: 100_200,
    });

    let lines = rendered_lines(&mut timeline);
    let row = lines
        .iter()
        .find(|line| line.contains("Turn completed in"))
        .expect("turn completion row should be rendered");

    assert!(row.starts_with("  Turn completed in 1.2 sec."));
    assert!(
        row.trim_end()
            .ends_with("↑ 46K  ↓ 1.2K  thinking 512  thread 100K tokens")
    );
}

#[test]
fn turn_completed_duration_summary_uses_human_units() {
    let mut timeline = TimelineState::default();
    timeline.push_turn_completed(TurnCompletedSummary {
        wall_elapsed: None,
        elapsed: Duration::from_secs(125),
        input_tokens: 400,
        output_tokens: 20,
        reasoning_tokens: None,
        thread_tokens: 420,
    });

    let lines = rendered_lines(&mut timeline);
    let row = lines
        .iter()
        .find(|line| line.contains("Turn completed in"))
        .expect("turn completion row should be rendered");

    assert_eq!(
        row.trim_end(),
        "  Turn completed in 2 min 5 sec.  ↑ 400  ↓ 20  thread 420 tokens"
    );
}

#[test]
fn long_wrapped_replies_stay_scrolled_to_their_last_line() {
    let mut timeline = TimelineState::default();
    // Two of these words do not fit on one row, so each row wastes space at its end.
    let paragraph = "configuration ".repeat(8);
    timeline.push_assistant_delta_immediate(
        &format!("{}THE END", format!("{paragraph}\n\n").repeat(6)),
        None,
    );
    let area = Rect::new(0, 0, 24, 20);
    let render = timeline.render(dark_theme(), area);
    let mut buffer = Buffer::empty(area);
    Paragraph::new(render.text)
        .scroll((render.text_scroll, 0))
        .wrap(Wrap { trim: false })
        .render(area, &mut buffer);
    let screen = area
        .positions()
        .map(|position| buffer[position].symbol())
        .collect::<String>();
    assert!(screen.contains("THE END"), "{screen}");
}

#[test]
fn reasoning_has_one_blank_row_on_each_side_whatever_the_model_sends() {
    let mut timeline = TimelineState::default();
    timeline.push_reasoning_delta("\n\nReading the diff next.\n\n");
    let lines = rendered_lines(&mut timeline);
    let text = lines
        .iter()
        .position(|line| line.contains("Reading the diff next."))
        .unwrap();
    let rail = |line: &String| !line.trim().is_empty();
    assert_eq!(lines[..text].iter().filter(|line| rail(line)).count(), 1);
    assert_eq!(
        lines[text + 1..].iter().filter(|line| rail(line)).count(),
        1,
        "{lines:#?}"
    );
}
