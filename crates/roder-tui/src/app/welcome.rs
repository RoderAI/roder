use ratatui::{Frame, layout::Rect, text::Line, widgets::Paragraph};

use super::Theme;

// Use single-column line art so the mark stays aligned across terminals.
const MARK: [&str; 5] = [
    "   ╲ │ ╱   ",
    "    ╲│╱    ",
    " ────✦──── ",
    "    ╱│╲    ",
    "   ╱ │ ╲   ",
];
const WIDTH: u16 = 11;
const HEIGHT: u16 = MARK.len() as u16;
const SETTLED_FRAME: u64 = 5;

#[derive(Default)]
pub(super) struct Welcome {
    start_frame: Option<u64>,
}

impl Welcome {
    pub(super) fn is_animating(&self, frame: u64) -> bool {
        self.start_frame
            .is_some_and(|start| frame.wrapping_sub(start) < SETTLED_FRAME)
    }

    pub(super) fn render(&mut self, f: &mut Frame<'_>, area: Rect, theme: Theme, frame: u64) {
        if area.width < WIDTH || area.height < HEIGHT {
            return;
        }
        let start = *self.start_frame.get_or_insert(frame);
        let elapsed = frame.wrapping_sub(start);
        let radius = (elapsed / 2).min(2) as usize;
        let style = if elapsed < SETTLED_FRAME {
            theme.accent_soft()
        } else {
            theme.muted()
        };
        let lines = MARK
            .iter()
            .enumerate()
            .map(|(i, row)| {
                if i.abs_diff(2) <= radius {
                    Line::styled(*row, style)
                } else {
                    Line::default()
                }
            })
            .collect::<Vec<_>>();
        let mark_area = Rect::new(
            area.x + (area.width - WIDTH) / 2,
            area.y + (area.height - HEIGHT) / 2,
            WIDTH,
            HEIGHT,
        );
        f.render_widget(Paragraph::new(lines), mark_area);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::app::tests::test_app;

    fn draw(
        app: &mut crate::app::TuiApp<roder_app_server::LocalAppClient>,
        terminal: &mut Terminal<TestBackend>,
    ) -> String {
        terminal.draw(|f| app.render(f)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn welcome_settles_and_disappears_for_drafts_and_transcript_content() {
        let mut app = test_app();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let first = draw(&mut app, &mut terminal);
        assert!(first.contains('✦'));
        assert!(!first.contains('╲'));
        assert!(app.selectable_lines.is_empty());
        assert!(app.is_ui_live());

        app.animation_frame = SETTLED_FRAME;
        assert!(draw(&mut app, &mut terminal).contains('╲'));
        assert!(!app.is_ui_live());

        app.composer.insert_str("a draft");
        assert!(!draw(&mut app, &mut terminal).contains('✦'));
        app.composer = super::super::composer_textarea(app.theme);
        assert!(draw(&mut app, &mut terminal).contains('✦'));

        app.timeline.push_user("hello");
        let transcript = draw(&mut app, &mut terminal);
        assert!(transcript.contains("hello"));
        assert!(!transcript.contains('✦'));
    }

    #[test]
    fn welcome_does_not_draw_when_the_transcript_is_too_small() {
        let mut welcome = Welcome::default();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|f| {
                welcome.render(
                    f,
                    Rect::new(0, 0, WIDTH, HEIGHT - 1),
                    Theme::for_dark_background(true),
                    0,
                );
            })
            .unwrap();
        assert!(
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .all(|cell| cell.symbol() == " ")
        );
        assert!(!welcome.is_animating(0));
    }

    #[test]
    fn welcome_does_not_draw_for_a_thread_with_unrendered_history() {
        let mut app = test_app();
        app.thread_message_count = 1;
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        assert!(!draw(&mut app, &mut terminal).contains('✦'));
    }
}
