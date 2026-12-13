mod diffs_and_markdown;
mod entries_and_collapse;
mod fuzz_rendering;
mod interaction_and_shell;
mod native_history;
mod streaming_and_reasoning;
mod virtualization_and_regions;

pub(super) use crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
pub(super) use ratatui::{
    layout::Rect,
    style::{Color, Modifier},
    text::Line,
};
pub(super) use roder_api::extension_state::ExtensionStoreScope;
pub(super) use roder_api::interactive::RegionKind;
pub(super) use std::time::{Duration, Instant};

pub(super) use super::super::Theme;
pub(super) use super::*;

pub(super) fn dark_theme() -> Theme {
    Theme::for_dark_background(true)
}

pub(super) fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

pub(super) fn render_at(timeline: &mut TimelineState, width: u16, height: u16) -> TimelineRender {
    timeline.render(dark_theme(), Rect::new(0, 0, width, height))
}

pub(super) fn rendered_lines(timeline: &mut TimelineState) -> Vec<String> {
    rendered_lines_at(timeline, 100, 20)
}

pub(super) fn rendered_lines_at(
    timeline: &mut TimelineState,
    width: u16,
    height: u16,
) -> Vec<String> {
    render_at(timeline, width, height)
        .text
        .lines
        .iter()
        .map(line_text)
        .collect()
}

pub(super) fn visible_lines(timeline: &mut TimelineState, height: u16) -> Vec<String> {
    let render = render_at(timeline, 100, height);
    let scroll = usize::from(render.text_scroll);
    render
        .text
        .lines
        .iter()
        .skip(scroll)
        .take(usize::from(height))
        .map(line_text)
        .collect()
}

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(super) fn left_click(column: u16, row: u16) -> MouseEvent {
    mouse_event(MouseEventKind::Down(MouseButton::Left), column, row)
}

pub(super) fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

pub(super) fn record_tool(timeline: &mut TimelineState, id: &str, name: &str, args: &str) {
    timeline.record_tool_requested(id.to_string(), ToolTimelineEntry::new(name, args));
}

pub(super) fn record_read_files(
    timeline: &mut TimelineState,
    id_prefix: &str,
    file_prefix: &str,
    count: usize,
) {
    for index in 0..count {
        timeline.record_tool_requested(
            format!("{id_prefix}_{index}"),
            ToolTimelineEntry::new(
                "read_file",
                format!(r#"{{"path":"{file_prefix}-{index}.rs"}}"#),
            ),
        );
    }
}
