use std::{num::NonZeroU16, ops::Range, sync::Arc};

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, ModifierKeyCode, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::{
    buffer::{Buffer, CellDiffOption, CellWidth},
    layout::Rect,
    style::{Color, Style},
    text::Text,
};

/// Ratatui spans have no user metadata. Use the otherwise unused underline
/// color to carry a link ID through Markdown tables, animation, and Paragraph's
/// wrapping. The tag is removed before the cells or spans leave the renderer.
#[derive(Debug, Default, Clone)]
pub(super) struct LinkTargets(Vec<Arc<str>>);

impl LinkTargets {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn truncate(&mut self, len: usize) {
        self.0.truncate(len);
    }

    pub(super) fn tag_url(&mut self, url: &str, style: Style) -> Style {
        if !["https://", "http://", "mailto:"].iter().any(|prefix| {
            url.strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty())
        }) || url.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return style;
        }
        if self.0.len() >= 0xFF_FFFF {
            return style;
        }
        self.0.push(Arc::from(url));
        let [_, r, g, b] = (self.0.len() as u32).to_be_bytes();
        style.underline_color(Color::Rgb(r, g, b))
    }

    fn index(&self, color: Color) -> Option<usize> {
        let Color::Rgb(r, g, b) = color else {
            return None;
        };
        let index = (usize::from(r) << 16 | usize::from(g) << 8 | usize::from(b)).checked_sub(1)?;
        (index < self.0.len()).then_some(index)
    }

    pub(super) fn strip_tags(&self, text: &mut Text<'_>) {
        if self.0.is_empty() {
            return;
        }
        for span in text.lines.iter_mut().flat_map(|line| &mut line.spans) {
            if span
                .style
                .underline_color
                .and_then(|c| self.index(c))
                .is_some()
            {
                span.style.underline_color = None;
            }
        }
    }

    pub(super) fn extract(&self, buffer: &mut Buffer, area: Rect, hits: &mut LinkHits) {
        hits.0.clear();
        if self.0.is_empty() {
            return;
        }
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buffer[(x, y)];
                let Some(index) = self.index(cell.underline_color) else {
                    continue;
                };
                cell.underline_color = Color::Reset;
                let end = x.saturating_add(cell.cell_width()).min(area.right());
                if end == x {
                    continue;
                }
                if let Some(previous) = hits.0.last_mut()
                    && previous.row == y
                    && previous.columns.end == x
                    && previous.index == index
                {
                    previous.columns.end = end;
                } else {
                    hits.0.push(LinkHit {
                        row: y,
                        columns: x..end,
                        index,
                        url: Arc::clone(&self.0[index]),
                    });
                }
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct LinkHits(Vec<LinkHit>);

#[derive(Debug)]
struct LinkHit {
    row: u16,
    columns: Range<u16>,
    index: usize,
    url: Arc<str>,
}

impl LinkHits {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn clicked(&self, mouse: MouseEvent) -> Option<Arc<str>> {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left)
            || !mouse
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
        {
            return None;
        }
        self.0
            .iter()
            .find(|hit| hit.row == mouse.row && hit.columns.contains(&mouse.column))
            .map(|hit| Arc::clone(&hit.url))
    }

    pub(super) fn encode_osc8(&self, buffer: &mut Buffer) {
        for hit in &self.0 {
            let mut x = hit.columns.start;
            while x < hit.columns.end {
                let cell = &mut buffer[(x, hit.row)];
                let Some(width) = NonZeroU16::new(cell.cell_width()) else {
                    x += 1;
                    continue;
                };
                let symbol = format!(
                    "\x1b]8;id=roder-{};{}\x1b\\{}\x1b]8;;\x1b\\",
                    hit.index,
                    hit.url,
                    cell.symbol(),
                );
                // The diff buffer must measure the glyph, not the OSC payload.
                cell.set_symbol(&symbol)
                    .set_diff_option(CellDiffOption::ForcedWidth(width));
                x = x.saturating_add(width.get());
            }
        }
    }
}

/// SGR mouse reports have a Ctrl bit but no Super/Cmd bit. Terminals using
/// the Kitty keyboard protocol can send the modifier's key events separately.
#[derive(Default)]
pub(super) struct CommandKey([bool; 2]);

impl CommandKey {
    pub(super) fn observe(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Modifier(ModifierKeyCode::LeftSuper) => {
                self.0[0] = key.kind != KeyEventKind::Release;
            }
            KeyCode::Modifier(ModifierKeyCode::RightSuper) => {
                self.0[1] = key.kind != KeyEventKind::Release;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn apply(&self, mut mouse: MouseEvent) -> MouseEvent {
        if self.0[0] || self.0[1] {
            mouse.modifiers.insert(KeyModifiers::SUPER);
        }
        mouse
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{
        Terminal,
        backend::{Backend, CrosstermBackend, TestBackend},
        layout::Position,
    };

    use super::*;
    use crate::app::tests::test_app;

    const URL: &str = "https://example.org/guide";

    fn click(x: u16, y: u16, modifiers: KeyModifiers) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers,
        }
    }

    fn draw<const WIDTH: u16>(
        app: &mut crate::app::TuiApp<roder_app_server::LocalAppClient>,
    ) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, 24)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn wrapped_styled_labels_are_clickable_at_their_rendered_cells() {
        let mut app = test_app();
        app.timeline.push_assistant_delta(
            &format!("Visit [**\u{754c}** part of a very long guide]({URL}) please."),
            None,
        );
        let buffer = draw::<23>(&mut app);
        let start = buffer
            .content
            .iter()
            .position(|cell| cell.symbol() == "\u{754c}")
            .map(|i| Position::from(buffer.pos_of(i)))
            .unwrap();
        let hit = |x, y, modifiers| app.transcript_links.clicked(click(x, y, modifiers));
        for x in [start.x, start.x + 1] {
            assert_eq!(hit(x, start.y, KeyModifiers::CONTROL).as_deref(), Some(URL));
            assert_eq!(hit(x, start.y, KeyModifiers::SUPER).as_deref(), Some(URL));
            assert_eq!(hit(x, start.y, KeyModifiers::NONE), None);
        }
        assert_eq!(hit(start.x - 1, start.y, KeyModifiers::CONTROL), None);
        assert!(
            (0..23).any(|x| hit(x, start.y + 1, KeyModifiers::CONTROL).as_deref() == Some(URL)),
            "link should also be clickable on its wrapped row"
        );
        assert_eq!(buffer[start].underline_color, Color::Reset);

        let mut encoded = buffer.clone();
        app.transcript_links.encode_osc8(&mut encoded);
        assert!(encoded[start].symbol().contains(URL));
        assert!(encoded[start].symbol().ends_with("\u{754c}\x1b]8;;\x1b\\"));
        assert_eq!(encoded[start].cell_width(), 2);
        assert_eq!(
            encoded[Position::new(start.x + 1, start.y)].symbol(),
            " ",
            "only the leading cell of a wide glyph emits text",
        );
        assert_eq!(encoded.diff(&encoded).len(), 0);
        let mut output = Vec::new();
        CrosstermBackend::new(&mut output)
            .draw(Buffer::empty(buffer.area).diff_iter(&encoded))
            .unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains(&format!(
            "\x1b]8;id=roder-0;{URL}\x1b\\\u{754c}\x1b]8;;\x1b\\"
        )));
        assert!(
            encoded
                .diff(&buffer)
                .iter()
                .any(|(x, y, cell)| *x == start.x && *y == start.y && cell.symbol() == "\u{754c}"),
            "removing the hyperlink must redraw the visible glyph"
        );

        let plain = click(start.x, start.y, KeyModifiers::NONE);
        app.handle_mouse(plain);
        assert!(
            app.mouse_selection.is_some(),
            "plain click still selects text"
        );
        let clicked = app.clicked_transcript_link(click(start.x, start.y, KeyModifiers::CONTROL));
        assert_eq!(clicked.as_deref(), Some(URL));
        assert!(app.mouse_selection.is_none());
        app.show_shortcuts_dialog = true;
        draw::<23>(&mut app);
        assert!(
            app.transcript_links.0.is_empty(),
            "dialogs hide link targets"
        );
    }

    #[test]
    fn links_inside_emphasis_and_bare_urls_are_clickable() {
        let cases = [
            (
                "- **[Sign up](https://e.org/a_b_c):** has `x`",
                "- Sign up: has x",
                "Sign up",
                "https://e.org/a_b_c",
            ),
            (
                "- _[Sign up](https://e.org/a_b) now_",
                "- Sign up now",
                "Sign up",
                "https://e.org/a_b",
            ),
            (
                "See https://e.org/a_b_c.",
                "See https://e.org/a_b_c.",
                "https://e.org/a_b_c",
                "https://e.org/a_b_c",
            ),
            (
                "(**https://e.org/x**)",
                "(https://e.org/x)",
                "https://e.org/x",
                "https://e.org/x",
            ),
            (
                "**foo_bar_baz at https://e.org**",
                "foo_bar_baz at https://e.org",
                "https://e.org",
                "https://e.org",
            ),
            ("***[Go](https://e.org)***", "Go", "Go", "https://e.org"),
        ];
        for (markdown, visible, label, url) in cases {
            let mut app = test_app();
            app.timeline.push_assistant_delta(markdown, None);
            let buffer = draw::<80>(&mut app);
            let row = (0..24)
                .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>())
                .position(|row| row.contains(visible))
                .unwrap_or_else(|| panic!("{markdown} should show {visible}"))
                as u16;
            let linked: String = (0..80)
                .filter(|x| {
                    app.transcript_links
                        .clicked(click(*x, row, KeyModifiers::CONTROL))
                        .as_deref()
                        == Some(url)
                })
                .map(|x| buffer[(x, row)].symbol())
                .collect();
            assert_eq!(linked, label, "{markdown}");
        }
    }

    #[test]
    fn table_and_scrolled_links_keep_their_own_destinations() {
        let mut app = test_app();
        app.timeline.push_assistant_delta(
            "| Topic | Link |\n|---|---|\n| SDK | [same](https://example.org/sdk) |\n| CLI | [same](https://example.org/cli) |\n",
            None,
        );
        for index in 0..30 {
            app.timeline
                .push_assistant_delta(&format!("\nline {index}"), None);
        }
        app.set_timeline_message_folding(false);
        draw::<60>(&mut app);
        assert!(
            app.transcript_links.0.is_empty(),
            "table is above the viewport"
        );
        for _ in 0..30 {
            app.timeline.handle_mouse(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 0,
                row: 2,
                modifiers: KeyModifiers::NONE,
            });
        }
        app.timeline.finish_scroll_for_test();
        draw::<60>(&mut app);
        let urls = app
            .transcript_links
            .0
            .iter()
            .map(|hit| hit.url.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(urls, ["https://example.org/sdk", "https://example.org/cli"]);
    }

    #[test]
    fn link_targets_reject_unsafe_schemes_and_control_sequences() {
        let mut targets = LinkTargets::default();
        for destination in [
            "/etc/passwd",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://example.org/\x1b\\",
            "https://example.org/\u{009c}",
            "https://example.org/\x07",
        ] {
            assert_eq!(targets.tag_url(destination, Style::new()), Style::new());
        }
        assert!(targets.0.is_empty());
    }

    #[test]
    fn separate_command_press_and_release_modify_only_clicks_while_held() {
        let mut command = CommandKey::default();
        let mouse = click(0, 0, KeyModifiers::NONE);
        let key = |kind| {
            KeyEvent::new_with_kind(
                KeyCode::Modifier(ModifierKeyCode::LeftSuper),
                KeyModifiers::SUPER,
                kind,
            )
        };
        assert_eq!(command.apply(mouse), mouse);
        assert!(command.observe(key(KeyEventKind::Press)));
        assert_eq!(command.apply(mouse).modifiers, KeyModifiers::SUPER);
        assert!(command.observe(key(KeyEventKind::Release)));
        assert_eq!(command.apply(mouse), mouse);
    }
}
