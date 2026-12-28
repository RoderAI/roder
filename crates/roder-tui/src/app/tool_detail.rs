use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap},
};

use super::mouse_layer::{Dismiss, MouseAction, MouseLayer};
use super::scroll_accel::{ScrollAccelState, ScrollDirection, ScrollSettings};
use super::tool_timeline::{ToolDetail, command_display_lines};
use super::{Theme, centered_rect};

#[derive(Debug, Clone)]
pub(super) struct ToolDetailModal {
    detail: ToolDetail,
    scroll: u16,
    horizontal_scroll: u16,
    wrap: bool,
    output_only: bool,
    scroll_accel: ScrollAccelState,
}

impl ToolDetailModal {
    pub(super) fn native(&self) -> super::NativePanel {
        let mut text = String::new();
        if !self.output_only {
            if let Some(command) = &self.detail.command {
                text.push_str(command);
                text.push('\n');
            }
            text.push_str(&self.detail.arguments);
            text.push('\n');
        }
        if let Some(output) = &self.detail.output {
            text.push_str(output);
        }
        super::NativePanel::new(&self.detail.title, text, [], usize::MAX)
            .keys(&[("Toggle output only", KeyCode::Char('o'))])
    }
    pub(super) fn new(detail: ToolDetail, scroll_settings: ScrollSettings) -> Self {
        Self {
            detail,
            scroll: 0,
            horizontal_scroll: 0,
            wrap: true,
            output_only: false,
            scroll_accel: ScrollAccelState::new(scroll_settings),
        }
    }

    pub(super) fn tool_id(&self) -> Option<&str> {
        self.detail.tool_id.as_deref()
    }

    pub(super) fn update_detail(&mut self, detail: ToolDetail) {
        self.detail = detail;
    }

    pub(super) fn handle_key(&mut self, key: KeyEvent) -> ToolDetailAction {
        match key.code {
            KeyCode::Esc => ToolDetailAction::Close,
            KeyCode::Char('j') | KeyCode::Down => {
                self.scroll_by(1);
                ToolDetailAction::Handled
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.scroll_by(-1);
                ToolDetailAction::Handled
            }
            KeyCode::PageDown => {
                self.scroll_by(12);
                ToolDetailAction::Handled
            }
            KeyCode::PageUp => {
                self.scroll_by(-12);
                ToolDetailAction::Handled
            }
            KeyCode::Home => {
                self.show_output_only(false);
                ToolDetailAction::Handled
            }
            KeyCode::Char('o' | 'O') => {
                self.show_output_only(!self.output_only);
                ToolDetailAction::Handled
            }
            KeyCode::Left if !self.wrap => {
                self.horizontal_scroll = self.horizontal_scroll.saturating_sub(8);
                ToolDetailAction::Handled
            }
            KeyCode::Right if !self.wrap => {
                self.horizontal_scroll = self.horizontal_scroll.saturating_add(8);
                ToolDetailAction::Handled
            }
            KeyCode::Char('w') | KeyCode::Char('W') => {
                self.wrap = !self.wrap;
                self.horizontal_scroll = 0;
                ToolDetailAction::Handled
            }
            _ => ToolDetailAction::Handled,
        }
    }

    fn show_output_only(&mut self, output_only: bool) {
        self.output_only = output_only;
        self.scroll_accel.reset();
        self.scroll = 0;
        self.horizontal_scroll = 0;
    }

    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent) -> bool {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                self.scroll_by_wheel(ScrollDirection::Down);
                true
            }
            MouseEventKind::ScrollUp => {
                self.scroll_by_wheel(ScrollDirection::Up);
                true
            }
            _ => true,
        }
    }

    fn scroll_by(&mut self, amount: i16) {
        self.scroll_accel.reset();
        let next = i32::from(self.scroll) + i32::from(amount);
        self.scroll = next.max(0).min(i32::from(u16::MAX)) as u16;
    }

    fn scroll_by_wheel(&mut self, direction: ScrollDirection) {
        self.scroll_accel.wheel(direction, Instant::now());
    }

    pub(super) fn advance_scroll(&mut self, now: Instant) -> bool {
        let rows = self.scroll_accel.advance(now);
        self.scroll = usize::from(self.scroll)
            .saturating_add_signed(rows)
            .min(usize::from(u16::MAX)) as u16;
        rows != 0
    }

    pub(super) fn next_scroll_frame(&self, now: Instant) -> Option<Duration> {
        self.scroll_accel.next_frame(now)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum ToolDetailAction {
    Close,
    Handled,
}

pub(super) fn render_tool_detail_modal(
    f: &mut Frame<'_>,
    area: Rect,
    modal: &ToolDetailModal,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let modal_area = tool_modal_area(area);
    f.render_widget(Clear, modal_area);

    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    let status = if modal.detail.failed {
        Span::styled("failed ", theme.error())
    } else if modal.detail.running {
        Span::styled("running ", theme.accent())
    } else {
        Span::styled("completed ", theme.muted())
    };
    let block = Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .padding(Padding::horizontal(2))
        .title(Line::from(vec![
            Span::styled(format!(" {} ", modal.detail.title), theme.accent()),
            Span::styled("· ", theme.subtle()),
            status,
        ]));
    let inner = block.inner(modal_area);
    f.render_widget(block, modal_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    f.render_widget(body_text(modal, theme), chunks[0]);
    f.render_widget(controls_line(modal, theme), chunks[1]);
    mouse.modal(
        f,
        modal_area,
        theme,
        "tool detail",
        Dismiss::Outside(MouseAction::key(KeyCode::Esc)),
    );
    mouse.keys(
        f.buffer_mut(),
        chunks[1],
        &[
            ("Esc close", KeyCode::Esc),
            ("o details", KeyCode::Char('o')),
            ("o output", KeyCode::Char('o')),
            ("w unwrap", KeyCode::Char('w')),
            ("w wrap", KeyCode::Char('w')),
        ],
    );
}

fn tool_modal_area(area: Rect) -> Rect {
    centered_rect(
        area,
        area.width.saturating_sub(8).max(area.width.min(1)),
        area.height.saturating_sub(6).max(area.height.min(1)),
    )
}

fn body_text(modal: &ToolDetailModal, theme: Theme) -> Paragraph<'static> {
    let paragraph = Paragraph::new(Text::from(detail_lines(modal, theme)))
        .style(theme.dialog_surface())
        .scroll((modal.scroll, modal.horizontal_scroll));
    if modal.wrap {
        paragraph.wrap(Wrap { trim: false })
    } else {
        paragraph
    }
}

fn detail_lines(modal: &ToolDetailModal, theme: Theme) -> Vec<Line<'static>> {
    let detail = &modal.detail;
    let mut lines = Vec::new();
    if !modal.output_only {
        if let Some(command) = detail.command.as_deref() {
            lines.push(section("Command", theme));
            lines.extend(command_display_lines(command).into_iter().enumerate().map(
                |(index, line)| {
                    Line::from(vec![
                        Span::styled(if index == 0 { "$ " } else { "  " }, theme.subtle()),
                        Span::styled(line.replace('\t', "    "), theme.text()),
                    ])
                },
            ));
            lines.push(Line::raw(""));
        }
        if !detail.arguments.trim().is_empty() {
            lines.push(section("Arguments", theme));
            arguments_lines(&detail.arguments, theme, &mut lines);
            lines.push(Line::raw(""));
        }
    }

    let output_label = if detail.failed && detail.tool_id.is_none() && detail.command.is_none() {
        "Response body"
    } else {
        "Output"
    };
    lines.push(section(output_label, theme));
    match detail
        .output
        .as_deref()
        .filter(|output| !output.trim().is_empty())
    {
        Some(output) => lines.extend(
            output
                .lines()
                .map(|line| Line::from(Span::styled(line.to_string(), theme.text()))),
        ),
        None => lines.push(Line::from(Span::styled(
            if detail.running {
                "Waiting for output…"
            } else {
                "No output"
            },
            theme.muted(),
        ))),
    }
    lines
}

fn section(label: &'static str, theme: Theme) -> Line<'static> {
    Line::from(Span::styled(label, theme.accent_soft()))
}

fn arguments_lines(arguments: &str, theme: Theme, lines: &mut Vec<Line<'static>>) {
    if let Ok(serde_json::Value::Object(fields)) = serde_json::from_str(arguments) {
        for (key, value) in fields {
            let (value, nested) = argument_text(&value);
            let key = Span::styled(format!("{key}: "), theme.muted());
            if nested {
                lines.push(Line::from(key));
                lines.extend(value.lines().map(|line| {
                    Line::styled(format!("  {}", line.replace('\t', "    ")), theme.text())
                }));
            } else {
                lines.push(Line::from(vec![key, Span::styled(value, theme.text())]));
            }
        }
    } else {
        lines.extend(
            arguments
                .lines()
                .map(|line| Line::styled(line.to_string(), theme.text())),
        );
    }
}

/// Scripts and structured values get their own indented block.
fn argument_text(value: &serde_json::Value) -> (String, bool) {
    if let Some(text) = value.as_str().filter(|text| text.trim_end().contains('\n')) {
        return (text.to_string(), true);
    }
    let compact = value.to_string();
    if (value.is_array() || value.is_object()) && compact.len() > 60 {
        return (serde_json::to_string_pretty(value).unwrap_or(compact), true);
    }
    (compact, false)
}

fn controls_line(modal: &ToolDetailModal, theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(vec![
        key_hint("Esc", theme),
        Span::styled(" close   ", theme.muted()),
        key_hint("o", theme),
        Span::styled(
            if modal.output_only {
                " details   "
            } else {
                " output   "
            },
            theme.muted(),
        ),
        key_hint("↑↓", theme),
        Span::styled(" scroll   ", theme.muted()),
        key_hint("w", theme),
        Span::styled(
            if modal.wrap {
                " unwrap"
            } else {
                " wrap   ←→ pan"
            },
            theme.muted(),
        ),
    ]))
    .style(theme.dialog_surface())
}

fn key_hint(label: &'static str, theme: Theme) -> Span<'static> {
    Span::styled(label.to_string(), theme.dialog_key())
}

#[cfg(test)]
pub(super) fn detail_lines_for_test(modal: &ToolDetailModal, theme: Theme) -> Vec<String> {
    detail_lines(modal, theme)
        .into_iter()
        .map(|line| {
            line.spans
                .into_iter()
                .map(|span| span.content.to_string())
                .collect::<String>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use ratatui::{Terminal, backend::TestBackend};

    fn modal(command: &str, arguments: &str) -> ToolDetailModal {
        ToolDetailModal::new(
            ToolDetail {
                tool_id: Some("call_1".to_string()),
                title: "Exec Command".to_string(),
                command: Some(command.to_string()),
                arguments: arguments.to_string(),
                output: Some("Exit code: 0\nOutput:\nhi".to_string()),
                failed: false,
                running: false,
            },
            ScrollSettings::default(),
        )
    }

    #[test]
    fn detail_shows_command_chain_and_remaining_arguments_as_fields() {
        let modal = modal(
            "printf '%s; %s' a b; git status && cargo test | head",
            r#"{"tty":false,"workdir":"/project"}"#,
        );
        let lines = detail_lines_for_test(&modal, Theme::for_dark_background(true));
        assert_eq!(
            &lines[..5],
            [
                "Command",
                "$ printf '%s; %s' a b;",
                "  git status &&",
                "  cargo test |",
                "  head"
            ]
        );
        assert!(lines.iter().any(|line| line == r#"workdir: "/project""#));
        assert!(lines.iter().any(|line| line == "tty: false"));
        assert!(lines.iter().any(|line| line == "hi"));
    }

    #[test]
    fn scripts_and_nested_arguments_are_laid_out_over_several_lines() {
        let arguments = serde_json::json!({
            "actions": [{"name": "navigate", "input": {"url": "http://localhost:5173/", "tabId": 1}}],
            "text": "const a = 1;\na + 1",
        });
        let modal = modal("x", &arguments.to_string());
        let lines = detail_lines_for_test(&modal, Theme::for_dark_background(true));
        for expected in [
            "actions: ",
            "      \"name\": \"navigate\"",
            "text: ",
            "  const a = 1;",
            "  a + 1",
        ] {
            assert!(
                lines
                    .iter()
                    .any(|line| line.trim_end_matches(',') == expected),
                "missing {expected:?} in {lines:#?}"
            );
        }
    }

    #[test]
    fn narrow_modal_wraps_command_and_can_jump_to_output() {
        let mut modal = modal(
            "echo alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo",
            "",
        );
        let theme = Theme::for_dark_background(true);
        let mut terminal = Terminal::new(TestBackend::new(44, 23)).unwrap();
        let mut draw = |modal: &ToolDetailModal| {
            terminal
                .draw(|f| {
                    render_tool_detail_modal(f, f.area(), modal, theme, &mut MouseLayer::default())
                })
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        let screen = draw(&modal);
        assert!(screen.contains("Exec Command"));
        assert!(screen.contains("juliet kilo"));
        assert!(!screen.contains("Arguments"));
        modal.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
        let screen = draw(&modal);
        assert!(screen.contains("Exit code: 0"));
        assert!(!screen.contains("juliet kilo"));
        modal.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        assert!(draw(&modal).contains("juliet kilo"));
    }
}
