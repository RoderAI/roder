use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;
use roder_api::policy_mode::PolicyMode;
use tui_textarea::{CursorMove, TextArea, WrapMode};

use super::composer_render::{ComposerChrome, apply_composer_style};
use super::{Theme, pretty_policy_mode_label};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ComposerMode {
    Chat,
    Shell,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ComposerKeyAction {
    Submit,
    Edited,
    Ignored,
}

impl ComposerMode {
    pub(super) fn is_shell(self) -> bool {
        matches!(self, Self::Shell)
    }

    pub(super) fn placeholder(self) -> &'static str {
        match self {
            Self::Chat => "Ask Roder to work on this repo",
            Self::Shell => "Run a shell command",
        }
    }
}

/// Policy + agent mode label ("Plan - Swarm"). Empty in Bypass, the default
/// mode, unless an agent mode is active.
pub(super) fn composer_mode_label(policy_mode: PolicyMode, agent_mode: Option<&str>) -> String {
    let policy_label = match policy_mode {
        PolicyMode::Bypass => "",
        _ => pretty_policy_mode_label(policy_mode),
    };
    match (policy_label.is_empty(), agent_mode) {
        (true, None) => String::new(),
        (true, Some(agent)) => agent.to_string(),
        (false, None) => policy_label.to_string(),
        (false, Some(agent)) => format!("{policy_label} - {agent}"),
    }
}

pub(super) fn composer_textarea(theme: Theme) -> TextArea<'static> {
    let mut composer = TextArea::default();
    apply_composer_style(
        &mut composer,
        ComposerChrome {
            theme,
            mode: ComposerMode::Chat,
            policy_mode: PolicyMode::Bypass,
            agent_mode: None,
            model: "",
        },
    );
    composer.set_wrap_mode(WrapMode::WordOrGlyph);
    composer
}

pub(super) fn composer_mode(composer: &TextArea<'_>) -> ComposerMode {
    composer_mode_from_text(&composer_text(composer))
}

pub(super) fn composer_mode_from_text(input: &str) -> ComposerMode {
    if input.starts_with('!') {
        ComposerMode::Shell
    } else {
        ComposerMode::Chat
    }
}

pub(super) fn composer_text(composer: &TextArea<'_>) -> String {
    composer.lines().join("\n")
}

pub(super) fn shell_command_from_input(input: &str) -> Option<String> {
    let command = input.strip_prefix('!')?.trim();
    (!command.is_empty()).then(|| command.to_string())
}

pub(super) fn native_edit(composer: &mut TextArea<'_>, key: KeyEvent) -> bool {
    match (key.code, key.modifiers) {
        (KeyCode::Backspace, KeyModifiers::SUPER) => {
            if composer.is_empty() {
                // Let the usual backspace handler remove the last attachment.
                return false;
            }
            if composer.selection_range().is_some() || composer.cursor().1 != 0 {
                composer.delete_line_by_head();
            }
        }
        (KeyCode::Char('z' | 'Z'), mods) if mods == (KeyModifiers::SUPER | KeyModifiers::SHIFT) => {
            composer.redo();
        }
        (KeyCode::Char('z'), KeyModifiers::SUPER) => {
            composer.undo();
        }
        _ => return false,
    }
    true
}

pub(super) fn handle_composer_key(composer: &mut TextArea<'_>, key: KeyEvent) -> ComposerKeyAction {
    if composer_key_inserts_newline(key) {
        composer.insert_newline();
        return ComposerKeyAction::Edited;
    }

    if key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE {
        return ComposerKeyAction::Submit;
    }

    if key.code == KeyCode::Enter {
        return ComposerKeyAction::Ignored;
    }

    if key.modifiers.contains(KeyModifiers::SUPER)
        && let Some(action) = handle_command_key(composer, key)
    {
        return action;
    }

    if composer.input(key) {
        ComposerKeyAction::Edited
    } else {
        ComposerKeyAction::Ignored
    }
}

pub(super) fn cursor_color(theme: Theme) -> Color {
    theme.muted
}

fn composer_key_inserts_newline(key: KeyEvent) -> bool {
    // Shift+Enter (Kitty CSI-u / enhanced keyboards).
    if key.code == KeyCode::Enter {
        return key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT);
    }

    // Fallback encodings used when the terminal cannot report Shift+Enter:
    // - Ctrl+J / Ctrl+Enter: classic terminal newline (LF)
    // - Ctrl+Shift+M: some terminals encode Shift+Enter this way
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if alt {
        return false;
    }

    match key.code {
        KeyCode::Char('j' | 'J') if ctrl && !shift => true,
        KeyCode::Char('m' | 'M') if ctrl && shift => true,
        // Some stacks surface bare LF as Char('\n').
        KeyCode::Char('\n') => true,
        _ => false,
    }
}

fn handle_command_key(composer: &mut TextArea<'_>, key: KeyEvent) -> Option<ComposerKeyAction> {
    match key.code {
        KeyCode::Backspace => Some(action_from_modified(composer.clear())),
        KeyCode::Delete => Some(action_from_modified(composer.delete_line_by_end())),
        KeyCode::Left | KeyCode::Home => {
            composer.move_cursor(CursorMove::Head);
            Some(ComposerKeyAction::Ignored)
        }
        KeyCode::Right | KeyCode::End => {
            composer.move_cursor(CursorMove::End);
            Some(ComposerKeyAction::Ignored)
        }
        KeyCode::Up => {
            composer.move_cursor(CursorMove::Top);
            Some(ComposerKeyAction::Ignored)
        }
        KeyCode::Down => {
            composer.move_cursor(CursorMove::Bottom);
            Some(ComposerKeyAction::Ignored)
        }
        _ => Some(ComposerKeyAction::Ignored),
    }
}

fn action_from_modified(modified: bool) -> ComposerKeyAction {
    if modified {
        ComposerKeyAction::Edited
    } else {
        ComposerKeyAction::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::style::Color;

    #[test]
    fn native_line_delete_and_undo_preserve_surrounding_text() {
        let mut editor = TextArea::new(vec!["keep".into(), "erase here".into()]);
        editor.move_cursor(CursorMove::Jump(1, 5));
        let cmd = KeyModifiers::SUPER;
        let delete = KeyEvent::new(KeyCode::Backspace, cmd);
        assert!(!native_edit(&mut TextArea::default(), delete));
        assert!(native_edit(&mut editor, delete));
        assert_eq!(editor.lines(), ["keep", " here"]);
        native_edit(&mut editor, delete);
        assert_eq!(editor.lines(), ["keep", " here"]);
        native_edit(&mut editor, KeyEvent::new(KeyCode::Char('z'), cmd));
        assert_eq!(editor.lines(), ["keep", "erase here"]);
        native_edit(
            &mut editor,
            KeyEvent::new(KeyCode::Char('z'), cmd | KeyModifiers::SHIFT),
        );
        assert_eq!(editor.lines(), ["keep", " here"]);
    }

    #[test]
    fn composer_cursor_uses_gray_instead_of_selection_pink() {
        for dark in [true, false] {
            let theme = Theme::for_dark_background(dark);

            assert_eq!(cursor_color(theme), theme.muted);
            assert_ne!(cursor_color(theme), theme.selection_bg);
            assert!(matches!(cursor_color(theme), Color::Indexed(240 | 244)));
        }
    }

    #[test]
    fn bypass_is_the_unlabeled_default_mode() {
        assert_eq!(composer_mode_label(PolicyMode::Bypass, None), "");
    }

    #[test]
    fn alternate_modes_are_labeled() {
        assert_eq!(composer_mode_label(PolicyMode::Default, None), "Approve");
        assert_eq!(composer_mode_label(PolicyMode::Plan, None), "Plan");
        assert_eq!(
            composer_mode_label(PolicyMode::AcceptAll, None),
            "Accept All"
        );
    }

    #[test]
    fn active_agent_mode_appends_to_policy_label() {
        assert_eq!(
            composer_mode_label(PolicyMode::Plan, Some("Swarm")),
            "Plan - Swarm"
        );
        // In Bypass the agent mode surfaces by itself.
        assert_eq!(
            composer_mode_label(PolicyMode::Bypass, Some("Swarm")),
            "Swarm"
        );
    }

    #[test]
    fn shift_enter_inserts_newline_instead_of_submitting() {
        let mut composer = TextArea::default();
        composer.insert_str("first");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)
            ),
            ComposerKeyAction::Edited
        );

        assert_eq!(composer_text(&composer), "first\n");
    }

    #[test]
    fn ctrl_shift_m_inserts_newline_for_shift_enter_encodings() {
        let mut composer = TextArea::default();
        composer.insert_str("first");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(
                    KeyCode::Char('M'),
                    KeyModifiers::CONTROL | KeyModifiers::SHIFT
                )
            ),
            ComposerKeyAction::Edited
        );

        assert_eq!(composer_text(&composer), "first\n");
    }

    #[test]
    fn ctrl_j_inserts_newline_as_terminal_fallback() {
        let mut composer = TextArea::default();
        composer.insert_str("first");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL)
            ),
            ComposerKeyAction::Edited
        );
        assert_eq!(composer_text(&composer), "first\n");
    }

    #[test]
    fn alt_enter_inserts_newline() {
        let mut composer = TextArea::default();
        composer.insert_str("first");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)
            ),
            ComposerKeyAction::Edited
        );
        assert_eq!(composer_text(&composer), "first\n");
    }

    #[test]
    fn enter_without_shift_submits() {
        let mut composer = TextArea::default();
        composer.insert_str("send me");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            ),
            ComposerKeyAction::Submit
        );
        assert_eq!(composer_text(&composer), "send me");
    }

    #[test]
    fn modified_enter_without_shift_does_not_submit() {
        let mut composer = TextArea::default();
        composer.insert_str("send me");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)
            ),
            ComposerKeyAction::Ignored
        );
        assert_eq!(composer_text(&composer), "send me");
    }

    #[test]
    fn ctrl_w_deletes_the_previous_word() {
        let mut composer = TextArea::default();
        composer.insert_str("hello world");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL)
            ),
            ComposerKeyAction::Edited
        );

        assert_eq!(composer_text(&composer), "hello ");
    }

    #[test]
    fn command_backspace_clears_the_composer() {
        let mut composer = TextArea::default();
        composer.insert_str("first line\nsecond line");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Backspace, KeyModifiers::SUPER)
            ),
            ComposerKeyAction::Edited
        );

        assert_eq!(composer_text(&composer), "");
    }

    #[test]
    fn command_delete_deletes_to_the_end_of_the_line() {
        let mut composer = TextArea::default();
        composer.insert_str("prefix suffix");
        for _ in 0..7 {
            composer.move_cursor(CursorMove::Back);
        }

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Delete, KeyModifiers::SUPER)
            ),
            ComposerKeyAction::Edited
        );

        assert_eq!(composer_text(&composer), "prefix");
    }

    #[test]
    fn unhandled_command_characters_do_not_insert_text() {
        let mut composer = TextArea::default();
        composer.insert_str("keep");

        assert_eq!(
            handle_composer_key(
                &mut composer,
                KeyEvent::new(KeyCode::Char('a'), KeyModifiers::SUPER)
            ),
            ComposerKeyAction::Ignored
        );

        assert_eq!(composer_text(&composer), "keep");
    }
}
