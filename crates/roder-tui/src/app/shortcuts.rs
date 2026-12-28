use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap},
};

use super::mouse_layer::{Dismiss, MouseAction, MouseLayer};
use super::{Theme, centered_rect};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum ComposerShortcutContext {
    Idle,
    Running,
    Timeline,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) struct Shortcut {
    pub keys: &'static str,
    pub action: &'static str,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct ShortcutGroup {
    title: &'static str,
    shortcuts: &'static [Shortcut],
}

const CYCLE_POLICY: Shortcut = Shortcut {
    keys: "shift+tab",
    action: "cycle mode",
};

const GLOBAL_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "ctrl+o",
        action: "switch threads",
    },
    Shortcut {
        keys: "ctrl+g",
        action: "edit thread goal",
    },
    Shortcut {
        keys: "?",
        action: "show shortcuts",
    },
    Shortcut {
        keys: "ctrl+p",
        action: "settings and menus",
    },
    Shortcut {
        keys: "ctrl+l",
        action: "toggle events",
    },
    Shortcut {
        keys: "left (empty input)",
        action: "agent overview; enter inspects, left/esc returns",
    },
    CYCLE_POLICY,
    Shortcut {
        keys: "esc",
        action: "interrupt or exit",
    },
    Shortcut {
        keys: "ctrl+c",
        action: "exit",
    },
];

const COMPOSER_IDLE_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "enter",
        action: "send",
    },
    Shortcut {
        keys: "shift+enter",
        action: "newline",
    },
    Shortcut {
        keys: "ctrl+j",
        action: "newline",
    },
    Shortcut {
        keys: "/",
        action: "commands",
    },
    Shortcut {
        keys: "tab",
        action: "timeline",
    },
    Shortcut {
        keys: "paste/drag",
        action: "attach images",
    },
    Shortcut {
        keys: "!",
        action: "shell",
    },
];

const COMPOSER_RUNNING_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "enter",
        action: "steer",
    },
    Shortcut {
        keys: "tab",
        action: "queue message",
    },
    Shortcut {
        keys: "shift+enter",
        action: "newline",
    },
    Shortcut {
        keys: "ctrl+j",
        action: "newline",
    },
    Shortcut {
        keys: "paste/drag",
        action: "attach images",
    },
    Shortcut {
        keys: "esc",
        action: "interrupt",
    },
];

const QUEUE_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "tab",
        action: "queue non-empty input during a run",
    },
    Shortcut {
        keys: "up",
        action: "edit latest queued message when input is empty",
    },
    Shortcut {
        keys: "alt+up/down",
        action: "pick a queued message, then move it",
    },
];

const TIMELINE_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "[ ] / { }",
        action: "jump prompts / replies",
    },
    Shortcut {
        keys: "j/k or arrows",
        action: "navigate tools",
    },
    Shortcut {
        keys: "pgup/pgdn",
        action: "scroll",
    },
    Shortcut {
        keys: "enter",
        action: "expand selected tool",
    },
    Shortcut {
        keys: "p",
        action: "play or pause selected video",
    },
    Shortcut {
        keys: "click/wheel",
        action: "select and scroll tools",
    },
    Shortcut {
        keys: "esc",
        action: "return to composer",
    },
];

const INTERACTIVE_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keys: "tab / shift+tab",
        action: "focus regions",
    },
    Shortcut {
        keys: "enter",
        action: "open or toggle focused region",
    },
    Shortcut {
        keys: "o",
        action: "open URL or file",
    },
    Shortcut {
        keys: "c",
        action: "copy selection",
    },
    Shortcut {
        keys: "p",
        action: "paste selection to composer",
    },
    Shortcut {
        keys: "a / r",
        action: "approve or reject hunk",
    },
    Shortcut {
        keys: "wheel / ctrl+wheel",
        action: "scroll or fast scroll",
    },
];

const TODO_SHORTCUTS: &[Shortcut] = &[Shortcut {
    keys: "ctrl+t",
    action: "toggle todos",
}];

const HELP_DIALOG_GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title: "Global",
        shortcuts: GLOBAL_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Composer",
        shortcuts: COMPOSER_IDLE_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Running Turn",
        shortcuts: COMPOSER_RUNNING_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Queue",
        shortcuts: QUEUE_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Timeline",
        shortcuts: TIMELINE_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Interactive Regions",
        shortcuts: INTERACTIVE_SHORTCUTS,
    },
    ShortcutGroup {
        title: "Todos",
        shortcuts: TODO_SHORTCUTS,
    },
];

const COMPOSER_TIMELINE_HINTS: &[Shortcut] = &[
    Shortcut {
        keys: "j/k",
        action: "navigate",
    },
    Shortcut {
        keys: "enter",
        action: "expand",
    },
];

/// Keep shortcuts separate so the composer can omit whole hints on narrow panes.
pub(super) fn composer_hints(
    context: ComposerShortcutContext,
    has_todos: bool,
) -> impl Iterator<Item = String> {
    let shortcuts: &[Shortcut] = match context {
        ComposerShortcutContext::Idle => &[],
        ComposerShortcutContext::Running => &[Shortcut {
            keys: "tab",
            action: "queue",
        }],
        ComposerShortcutContext::Timeline => COMPOSER_TIMELINE_HINTS,
    };
    shortcuts
        .iter()
        .map(shortcut_hint)
        .chain(std::iter::once("? shortcuts".to_string()))
        .chain(has_todos.then(|| shortcut_hint(&TODO_SHORTCUTS[0])))
}

pub(super) fn should_open_shortcuts_dialog(
    key: KeyEvent,
    composer_empty: bool,
    composer_focused: bool,
) -> bool {
    key.code == KeyCode::Char('?')
        && key.modifiers.difference(KeyModifiers::SHIFT).is_empty()
        && composer_empty
        && composer_focused
}

pub(super) fn shortcut_dialog_close_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?'))
}

pub(super) fn render_shortcuts_dialog(
    f: &mut Frame<'_>,
    area: Rect,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let dialog_area = centered_rect(
        area,
        area.width.saturating_sub(8).min(86).max(area.width.min(1)),
        area.height
            .saturating_sub(4)
            .min(28)
            .max(area.height.min(1)),
    );
    f.render_widget(Clear, dialog_area);

    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    let block = Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .padding(Padding::horizontal(2))
        .title(Span::styled(" shortcuts  [?] ", theme.accent()));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    f.render_widget(shortcut_lines(theme), chunks[0]);
    f.render_widget(controls_line(theme), chunks[1]);
    mouse.modal(
        f,
        dialog_area,
        theme,
        "shortcuts",
        Dismiss::Outside(MouseAction::CloseShortcuts),
    );
    for hint in ["Esc close", "? close", "Enter close"] {
        mouse.label(f.buffer_mut(), chunks[1], hint, MouseAction::CloseShortcuts);
    }
}

pub(super) fn native_help_text() -> String {
    HELP_DIALOG_GROUPS
        .iter()
        .map(|g| {
            format!(
                "{}
{}",
                g.title,
                g.shortcuts
                    .iter()
                    .filter(|s| **s != CYCLE_POLICY
                        && !matches!(s.keys, "ctrl+o" | "ctrl+g" | "[ ] / { }"))
                    .map(|s| format!("{}    {}", s.keys, s.action))
                    .collect::<Vec<_>>()
                    .join(
                        "
"
                    )
            )
        })
        .collect::<Vec<_>>()
        .join(
            "

",
        )
}
fn shortcut_lines(theme: Theme) -> Paragraph<'static> {
    let mut lines = Vec::new();
    for (index, group) in HELP_DIALOG_GROUPS.iter().enumerate() {
        if index > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(Line::from(Span::styled(group.title, theme.strong())));
        for shortcut in group.shortcuts {
            lines.push(Line::from(vec![
                Span::styled(format!("  {:<18}", shortcut.keys), theme.dialog_key()),
                Span::styled(shortcut.action, theme.muted()),
            ]));
        }
    }

    Paragraph::new(Text::from(lines))
        .style(theme.dialog_surface())
        .wrap(Wrap { trim: false })
}

fn controls_line(theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(vec![
        Span::styled("Esc", theme.dialog_key()),
        Span::styled(" close   ", theme.muted()),
        Span::styled("?", theme.dialog_key()),
        Span::styled(" close   ", theme.muted()),
        Span::styled("Enter", theme.dialog_key()),
        Span::styled(" close", theme.muted()),
    ]))
    .style(theme.dialog_surface())
}

fn shortcut_hint(shortcut: &Shortcut) -> String {
    format!("{} {}", shortcut.keys, shortcut.action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composer_hints_match_focus_and_do_not_repeat_interrupt() {
        assert_eq!(
            composer_hints(ComposerShortcutContext::Idle, true).collect::<Vec<_>>(),
            ["? shortcuts", "ctrl+t toggle todos"]
        );
        assert_eq!(
            composer_hints(ComposerShortcutContext::Running, false).collect::<Vec<_>>(),
            ["tab queue", "? shortcuts"]
        );
        assert_eq!(
            composer_hints(ComposerShortcutContext::Timeline, false).collect::<Vec<_>>(),
            ["j/k navigate", "enter expand", "? shortcuts"]
        );
    }

    #[test]
    fn question_mark_opens_help_only_from_empty_focused_composer() {
        let question = KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT);

        assert!(should_open_shortcuts_dialog(question, true, true));
        assert!(!should_open_shortcuts_dialog(question, false, true));
        assert!(!should_open_shortcuts_dialog(question, true, false));
    }

    #[test]
    fn shortcut_dialog_has_close_keys() {
        assert!(shortcut_dialog_close_key(KeyEvent::new(
            KeyCode::Esc,
            KeyModifiers::NONE
        )));
        assert!(shortcut_dialog_close_key(KeyEvent::new(
            KeyCode::Char('?'),
            KeyModifiers::SHIFT
        )));
    }

    #[test]
    fn shortcut_dialog_documents_interactive_keymap() {
        assert!(
            HELP_DIALOG_GROUPS
                .iter()
                .any(|group| group.title == "Interactive Regions")
        );
        assert!(
            INTERACTIVE_SHORTCUTS
                .iter()
                .any(|shortcut| shortcut.action == "copy selection")
        );
        assert!(
            INTERACTIVE_SHORTCUTS
                .iter()
                .any(|shortcut| shortcut.keys == "wheel / ctrl+wheel")
        );
    }
}
