//! Choosing a queued prompt and moving it, with the keyboard, its arrow buttons
//! or by dragging.

use std::ops::Range;

use super::mouse_layer::{MouseAction, MouseLayer};
use super::*;

const VISIBLE_ROWS: usize = 3;

#[derive(Debug, Default)]
pub(in crate::app) struct QueueReorder {
    /// The `client_id` of the chosen prompt, so it stays chosen as others are sent.
    picked: Option<u64>,
    /// The first queue row on screen.
    first: usize,
    dragged: bool,
}

impl<C: AppClient> TuiApp<C> {
    /// Where the chosen prompt is among this thread's queued prompts.
    pub(super) fn picked_queue_position(&self) -> Option<usize> {
        let picked = self.queue_reorder.picked?;
        self.visible_queued_prompts()
            .position(|(_, prompt)| prompt.client_id == picked)
    }

    /// The rows on screen: from the next prompt to run, unless one is picked.
    fn queue_window(&self) -> Range<usize> {
        let count = self.queued_prompt_count();
        let first = self.picked_queue_position().map_or(0, |_| {
            self.queue_reorder
                .first
                .min(count.saturating_sub(VISIBLE_ROWS))
        });
        first..count.min(first + VISIBLE_ROWS)
    }

    fn pick_queue_position(&mut self, position: usize) {
        let picked = self
            .visible_queued_prompts()
            .nth(position)
            .map(|(_, prompt)| prompt.client_id);
        let first = self.queue_window().start;
        self.queue_reorder.picked = picked;
        self.show_queue_position(first, position);
    }

    /// Scroll from `first` just far enough to show `position`.
    fn show_queue_position(&mut self, first: usize, position: usize) {
        self.queue_reorder.first =
            first.clamp((position + 1).saturating_sub(VISIBLE_ROWS), position);
    }

    fn move_picked_prompt(&mut self, to: usize) {
        let (Some(id), Some(from)) = (self.queue_reorder.picked, self.picked_queue_position())
        else {
            return;
        };
        let target = self
            .visible_queued_prompts()
            .nth(to)
            .map(|(_, prompt)| prompt.client_id);
        if let Some(target_id) = target {
            let after = to > from;
            let first = self.queue_window().start;
            self.change_local_queue(id, NativeQueueAction::Move { target_id, after });
            self.show_queue_position(first, to);
        }
    }

    /// Move the prompt at queue `index` one place. It stays picked, so it is
    /// highlighted and the rows follow it.
    pub(super) fn move_queued_prompt(&mut self, index: usize, up: bool) {
        let Some(position) = self
            .visible_queued_prompts()
            .position(|(queued, _)| queued == index)
        else {
            return;
        };
        self.pick_queue_position(position);
        self.move_picked_prompt(if up {
            position.saturating_sub(1)
        } else {
            position + 1
        });
    }

    /// Alt+Up/Down picks a prompt. While one is picked, Up/Down pick another,
    /// Alt+Up/Down move it, and any other key puts it down.
    pub(super) fn handle_queue_reorder_key(&mut self, key: KeyEvent) -> bool {
        let up = key.code == KeyCode::Up;
        let arrow = up || key.code == KeyCode::Down;
        let last = self.queued_prompt_count().saturating_sub(1);
        let Some(position) = self.picked_queue_position() else {
            self.queue_reorder.picked = None;
            let pick = arrow && key.modifiers == KeyModifiers::ALT && last > 0;
            if pick {
                self.pick_queue_position(if up { last } else { 0 });
            }
            return pick;
        };
        let next = if up {
            position.saturating_sub(1)
        } else {
            (position + 1).min(last)
        };
        if arrow && key.modifiers.is_empty() {
            self.pick_queue_position(next);
            return true;
        }
        if arrow && key.modifiers == KeyModifiers::ALT {
            self.move_picked_prompt(next);
            return true;
        }
        self.queue_reorder.picked = None;
        matches!(key.code, KeyCode::Enter | KeyCode::Esc) && key.modifiers.is_empty()
    }

    /// Follow a press on a queue row. Call after the mouse layer saw the event.
    pub(super) fn drag_queued_prompt(&mut self, kind: MouseEventKind) {
        if kind == MouseEventKind::Up(MouseButton::Left) {
            if std::mem::take(&mut self.queue_reorder.dragged) {
                self.queue_reorder.picked = None;
            }
            return;
        }
        if !self.mouse.queue_row_pressed() {
            return;
        }
        let Some(index) = self.mouse.queue_row_at_pointer() else {
            return;
        };
        let Some(position) = self
            .visible_queued_prompts()
            .position(|(queued, _)| queued == index)
        else {
            return;
        };
        match kind {
            MouseEventKind::Down(MouseButton::Left) => self.pick_queue_position(position),
            MouseEventKind::Drag(MouseButton::Left)
                if self
                    .picked_queue_position()
                    .is_some_and(|picked| picked != position) =>
            {
                self.queue_reorder.dragged = true;
                self.move_picked_prompt(position);
            }
            _ => {}
        }
    }

    pub(in crate::app) fn render_queued_prompt_bar(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        f.render_widget(self.queued_prompt_bar(), area);
        let indices = self
            .visible_queued_prompts()
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let window = self.queue_window();
        let row = |offset: usize| {
            Rect::new(area.x, area.y + offset as u16, area.width, 1).intersection(area)
        };
        // Dragging onto the lines around the rows reaches the hidden prompts.
        if window.start > 0 {
            mouse.queue_row(row(0), indices[window.start - 1]);
        }
        if window.end < indices.len() {
            mouse.queue_row(row(window.len() + 1), indices[window.end]);
        }
        for (offset, position) in window.clone().enumerate() {
            mouse.queue_row(row(offset + 1), indices[position]);
        }
        for button in queued_prompt_buttons(area, window.len()) {
            let position = window.start + button.index;
            let nowhere_to_go = match button.action {
                QueuedPromptAction::MoveUp => position == 0,
                QueuedPromptAction::MoveDown => position + 1 == indices.len(),
                _ => false,
            };
            if nowhere_to_go {
                continue;
            }
            f.render_widget(Clear, button.area);
            f.render_widget(
                Paragraph::new(queued_prompt_action_label(button.action))
                    .style(queued_prompt_action_style(button.action, self.theme)),
                button.area,
            );
            mouse.button(
                button.area,
                MouseAction::QueuedPrompt(indices[position], button.action),
            );
        }
    }

    fn queued_prompt_bar(&self) -> Paragraph<'static> {
        let picked = self.picked_queue_position();
        let count = self.queued_prompt_count();
        let window = self.queue_window();
        let hint = if picked.is_some() {
            "  Up/Down choose, Alt+Up/Down move, Enter done"
        } else if self.queue_paused() {
            "  paused: empty Enter resumes"
        } else if count > 1 {
            "  Up edits; ↑ ↓, drag or Alt+Up/Down reorder"
        } else {
            "  Up edits"
        };
        let mut lines = vec![Line::from(vec![
            Span::styled("Queued follow-up inputs", self.theme.strong()),
            Span::styled(hint, self.theme.subtle()),
        ])];
        lines.extend(
            self.visible_queued_prompts()
                .enumerate()
                .skip(window.start)
                .take(window.len())
                .map(|(position, (_, prompt))| {
                    let line = queued_prompt_line(position, &prompt.display, self.theme);
                    if picked == Some(position) {
                        line.patch_style(self.theme.selected())
                    } else {
                        line
                    }
                }),
        );
        let hidden = count - window.len();
        if hidden > 0 {
            lines.push(Line::from(Span::styled(
                format!("↳ ... {hidden} more queued input{}", plural_s(hidden)),
                self.theme.muted(),
            )));
        }
        // No wrapping: each prompt's buttons are on its own row.
        Paragraph::new(Text::from(lines)).style(self.theme.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{mouse::Screen, test_app};

    fn app(prompts: &[&str]) -> TuiApp<LocalAppClient> {
        let mut app = test_app();
        app.active_turn_id = Some("turn".into());
        for prompt in prompts {
            app.queue_prepared_prompt(PendingPrompt::with_images(*prompt, *prompt, vec![]));
        }
        app
    }

    fn order(app: &TuiApp<LocalAppClient>) -> String {
        app.visible_queued_prompts()
            .map(|(_, prompt)| prompt.message.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    async fn press(app: &mut TuiApp<LocalAppClient>, code: KeyCode, modifiers: KeyModifiers) {
        app.handle_input_event(Event::Key(KeyEvent::new(code, modifiers)))
            .await;
    }

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const ALT: KeyModifiers = KeyModifiers::ALT;

    #[tokio::test]
    async fn any_prompt_can_be_picked_and_moved_with_the_keyboard() {
        let mut app = app(&["one", "two", "three", "four"]);
        press(&mut app, KeyCode::Up, ALT).await;
        assert_eq!(order(&app), "one two three four", "the first press picks");
        press(&mut app, KeyCode::Up, NONE).await;
        press(&mut app, KeyCode::Up, ALT).await;
        assert_eq!(order(&app), "one three two four");
        press(&mut app, KeyCode::Up, ALT).await;
        press(&mut app, KeyCode::Up, ALT).await;
        assert_eq!(order(&app), "three one two four", "stops at the top");
        press(&mut app, KeyCode::Down, ALT).await;
        assert_eq!(order(&app), "one three two four");

        press(&mut app, KeyCode::Enter, NONE).await;
        assert_eq!(app.picked_queue_position(), None);
        assert_eq!(app.queued_prompt_count(), 4);
        press(&mut app, KeyCode::Up, NONE).await;
        assert_eq!(composer_text(&app.composer), "four", "Up edits again");
    }

    #[tokio::test]
    async fn typing_puts_the_prompt_down_and_a_sent_prompt_is_no_longer_picked() {
        let mut app = app(&["one", "two"]);
        press(&mut app, KeyCode::Down, ALT).await;
        press(&mut app, KeyCode::Char('x'), NONE).await;
        assert_eq!(composer_text(&app.composer), "x");
        assert_eq!(app.picked_queue_position(), None);

        press(&mut app, KeyCode::Down, ALT).await;
        assert_eq!(app.picked_queue_position(), Some(0));
        app.delete_queued_prompt(0);
        press(&mut app, KeyCode::Down, ALT).await;
        assert_eq!(order(&app), "two");
        assert_eq!(app.picked_queue_position(), None);
    }

    #[tokio::test]
    async fn the_rows_follow_the_picked_prompt() {
        let mut app = app(&["one", "two", "three", "four", "five"]);
        let mut screen = Screen::new(100, 30);
        let text = screen.draw(&mut app);
        assert!(text.contains("↳ one") && !text.contains("↳ four"), "{text}");
        assert!(text.contains("2 more queued inputs"), "{text}");

        press(&mut app, KeyCode::Up, ALT).await;
        let text = screen.draw(&mut app);
        assert!(text.contains("↳ five  #5"), "{text}");
        assert!(!text.contains("↳ two"), "{text}");
        assert!(text.contains("Alt+Up/Down move, Enter done"), "{text}");
    }

    #[tokio::test]
    async fn rows_can_be_dragged_past_the_visible_ones_and_buttons_still_work() {
        let mut app = app(&["one", "two", "three", "four"]);
        let mut screen = Screen::new(100, 30);
        let text = screen.draw(&mut app);
        let header = text
            .lines()
            .position(|line| line.contains("Queued follow-up"))
            .unwrap() as u16;
        let left = MouseButton::Left;
        for (kind, row) in [
            (MouseEventKind::Down(left), 1),
            (MouseEventKind::Drag(left), 2),
            (MouseEventKind::Drag(left), 3),
        ] {
            screen.send(&mut app, kind, (5, header + row)).await;
        }
        assert_eq!(order(&app), "two three one four");
        // The "more" line stands for the next hidden prompt.
        screen
            .send(&mut app, MouseEventKind::Drag(left), (5, header + 4))
            .await;
        assert_eq!(order(&app), "two three four one");
        screen
            .send(&mut app, MouseEventKind::Up(left), (5, header + 4))
            .await;
        assert_eq!(app.picked_queue_position(), None);

        // The rows start at the next prompt to run again.
        assert_eq!(app.queue_window(), 0..3);
        let delete = MouseAction::QueuedPrompt(1, QueuedPromptAction::Delete);
        screen.click(&mut app, &delete).await;
        assert_eq!(order(&app), "two four one");
    }

    #[tokio::test]
    async fn arrow_buttons_move_a_row_and_are_absent_at_the_ends() {
        let up = |index| MouseAction::QueuedPrompt(index, QueuedPromptAction::MoveUp);
        let down = |index| MouseAction::QueuedPrompt(index, QueuedPromptAction::MoveDown);
        let mut app = app(&["one", "two", "three", "four"]);
        let mut screen = Screen::new(100, 30);
        screen.draw(&mut app);
        assert!(app.mouse.position_of(&up(0)).is_none());

        screen.click(&mut app, &up(1)).await;
        assert_eq!(order(&app), "two one three four");
        screen.click(&mut app, &down(2)).await;
        assert_eq!(order(&app), "two one four three");
        let text = screen.draw(&mut app);
        assert!(text.contains("↳ three  #4"), "follows the row: {text}");
        assert!(app.mouse.position_of(&up(3)).is_some());
        assert!(app.mouse.position_of(&down(3)).is_none());
    }
}
