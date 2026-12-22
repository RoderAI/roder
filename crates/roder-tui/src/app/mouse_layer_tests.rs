use ratatui::{Terminal, backend::TestBackend, style::Modifier};

use super::*;

const AREA: Rect = Rect::new(0, 0, 40, 10);

fn event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn down(mouse: &mut MouseLayer, column: u16, row: u16) -> MouseOutcome {
    mouse.handle(event(MouseEventKind::Down(MouseButton::Left), column, row))
}

fn up(mouse: &mut MouseLayer, column: u16, row: u16) -> MouseOutcome {
    mouse.handle(event(MouseEventKind::Up(MouseButton::Left), column, row))
}

fn draw(mouse: &mut MouseLayer, paint: impl FnOnce(&mut Frame<'_>, &mut MouseLayer)) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(AREA.width, AREA.height)).unwrap();
    terminal
        .draw(|frame| {
            mouse.begin_frame();
            paint(frame, mouse);
            mouse.end_frame(frame.buffer_mut(), Theme::for_terminal());
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn dialog(frame: &mut Frame<'_>, mouse: &mut MouseLayer, id: &str, dismiss: Dismiss) {
    let area = Rect::new(10, 2, 20, 5);
    mouse.modal(frame, area, Theme::for_terminal(), id, dismiss);
}

#[test]
fn a_click_needs_press_and_release_on_the_same_target() {
    let mut mouse = MouseLayer::default();
    mouse.button(Rect::new(0, 0, 5, 1), MouseAction::OpenMenu);
    mouse.button(Rect::new(5, 0, 5, 1), MouseAction::OpenModels);

    assert_eq!(down(&mut mouse, 1, 0), MouseOutcome::Consumed);
    assert_eq!(
        up(&mut mouse, 4, 0),
        MouseOutcome::Activate(MouseAction::OpenMenu)
    );
    down(&mut mouse, 1, 0);
    assert_eq!(up(&mut mouse, 6, 0), MouseOutcome::Consumed);
    // A drag that began in the transcript belongs to text selection.
    assert_eq!(down(&mut mouse, 1, 5), MouseOutcome::Pass);
    assert_eq!(up(&mut mouse, 1, 0), MouseOutcome::Pass);
}

#[test]
fn a_dialog_that_appears_mid_click_is_not_answered() {
    let mut mouse = MouseLayer::default();
    let yes = |frame: &mut Frame<'_>, mouse: &mut MouseLayer, id: &str| {
        dialog(frame, mouse, id, Dismiss::Never);
        mouse.button(Rect::new(12, 4, 5, 1), MouseAction::key(KeyCode::Enter));
    };
    draw(&mut mouse, |frame, mouse| yes(frame, mouse, "first"));
    down(&mut mouse, 13, 4);
    draw(&mut mouse, |frame, mouse| yes(frame, mouse, "second"));
    assert_eq!(up(&mut mouse, 13, 4), MouseOutcome::Consumed);

    down(&mut mouse, 13, 4);
    draw(&mut mouse, |frame, mouse| yes(frame, mouse, "second"));
    assert!(matches!(up(&mut mouse, 13, 4), MouseOutcome::Activate(_)));
}

#[test]
fn dialogs_block_what_they_cover_and_choose_how_to_close() {
    let mut mouse = MouseLayer::default();
    let close = MouseAction::CloseMenu;
    for (dismiss, outside, corner) in [
        (Dismiss::Never, None, None),
        (Dismiss::Button(close.clone()), None, Some(close.clone())),
        (
            Dismiss::Outside(close.clone()),
            Some(close.clone()),
            Some(close.clone()),
        ),
    ] {
        draw(&mut mouse, |frame, mouse| {
            mouse.button(AREA, MouseAction::OpenMenu);
            dialog(frame, mouse, "dialog", dismiss);
        });
        assert_eq!(mouse.action_at(0, 0), outside);
        assert_eq!(mouse.action_at(28, 2), corner);
        assert_eq!(mouse.action_at(15, 4), None);
        assert_eq!(down(&mut mouse, 15, 4), MouseOutcome::Consumed);
    }
}

#[test]
fn hints_become_buttons_only_where_they_are_fully_visible() {
    let mut mouse = MouseLayer::default();
    let buffer = draw(&mut mouse, |frame, mouse| {
        let line = Rect::new(0, 0, 21, 1);
        frame.render_widget(Paragraph::new("Clap save  p save  Esc close"), line);
        mouse.keys(
            frame.buffer_mut(),
            line,
            &[
                ("p save", KeyCode::Char('p')),
                ("Esc close", KeyCode::Esc),
                ("not here", KeyCode::Enter),
            ],
        );
    });
    let save = Some(MouseAction::key(KeyCode::Char('p')));
    assert_eq!(buffer[(11, 0)].symbol(), "p");
    assert_eq!(mouse.action_at(11, 0), save);
    assert_eq!(mouse.action_at(16, 0), save);
    assert_eq!(mouse.action_at(3, 0), None, "part of the word Clap");
    assert_eq!(mouse.action_at(19, 0), None, "Esc close was cut off");
}

#[test]
fn rows_follow_scrolling_and_skip_what_does_not_fit() {
    let mut mouse = MouseLayer::default();
    mouse.list(Rect::new(0, 1, 10, 5), MenuList::Palette, 3, 9, |index| {
        if index == 4 { 1 } else { 2 }
    });
    let row = |index| Some(MouseAction::Row(MenuList::Palette, index));
    assert_eq!(mouse.action_at(0, 0), None);
    assert_eq!(mouse.action_at(0, 2), row(3));
    assert_eq!(mouse.action_at(0, 3), row(4));
    assert_eq!(mouse.action_at(9, 5), row(5));
    assert_eq!(mouse.action_at(0, 6), None);
}

#[test]
fn hovering_highlights_the_button_a_click_would_trigger() {
    let mut mouse = MouseLayer::default();
    let button = Rect::new(4, 8, 6, 1);
    let mut highlighted = |column, row| {
        mouse.handle(event(MouseEventKind::Moved, column, row));
        let buffer = draw(&mut mouse, |_, mouse| {
            mouse.region(Rect::new(0, 0, 20, 7), button, MouseAction::OpenMenu);
            mouse.button(button, MouseAction::OpenMenu);
        });
        AREA.positions()
            .filter(|at| buffer[*at].modifier.contains(Modifier::REVERSED))
            .collect::<Vec<_>>()
    };
    let cells = button.positions().collect::<Vec<_>>();
    assert_eq!(highlighted(5, 8), cells);
    assert_eq!(highlighted(5, 3), cells);
    assert!(highlighted(30, 3).is_empty());
}

#[test]
fn wrapped_rows_match_a_wrapping_paragraph() {
    assert_eq!(wrapped_rows(&Line::raw(""), 10), 1);
    assert_eq!(wrapped_rows(&Line::raw("short"), 10), 1);
    assert_eq!(wrapped_rows(&Line::raw("alpha bravo charlie"), 10), 3);
}
