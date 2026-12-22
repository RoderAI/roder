use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap},
};
use tui_textarea::{CursorMove, TextArea};

use super::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer, wrapped_rows};
use super::{
    ConfirmChoice, ConfirmDialogState, Theme, UserInputDialogState, UserInputKeyAction,
    UserInputQuestion, centered_rect,
};

pub(super) struct DialogCopy {
    pub(super) title: String,
    pub(super) context: String,
    pub(super) heading: String,
    pub(super) detail: String,
    pub(super) confirm_label: String,
}

pub(super) fn render_confirm_dialog(
    f: &mut Frame<'_>,
    area: Rect,
    state: &ConfirmDialogState,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let dialog_area = centered_rect(area, dialog_width(area), 9.min(area.height));
    let shadow_area = shadow_rect(dialog_area, area);
    let copy = dialog_copy(&state.dialog);

    f.render_widget(Clear, shadow_area);
    f.render_widget(Paragraph::new("").style(theme.dialog_shadow()), shadow_area);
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
        .title(Span::styled(format!(" {} ", copy.title), theme.accent()));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    f.render_widget(context_line(&copy.context, theme), chunks[0]);
    f.render_widget(heading_line(&copy.heading, theme), chunks[1]);
    f.render_widget(detail_text(&copy.detail, theme), chunks[2]);
    f.render_widget(
        action_line(&copy.confirm_label, state.terminal_choice(), theme),
        chunks[3],
    );
    f.render_widget(controls_line(theme), chunks[4]);

    let answer = |yes| MouseAction::Confirm {
        dialog: state.dialog.clone(),
        yes,
    };
    // A tool waiting for approval must never be answered by a stray click.
    let dismiss = if matches!(state.dialog, ConfirmDialog::ToolApproval { .. }) {
        Dismiss::Never
    } else {
        Dismiss::Outside(answer(false))
    };
    mouse.modal(
        f,
        dialog_area,
        theme,
        format!("confirm {:?}", state.dialog),
        dismiss,
    );
    let [yes, no] = action_labels(&copy.confirm_label);
    mouse.label(f.buffer_mut(), chunks[3], &yes, answer(true));
    mouse.label(f.buffer_mut(), chunks[3], &no, answer(false));
}

fn context_line(context: &str, theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(Span::styled(
        context.to_string(),
        theme.accent_soft(),
    )))
    .style(theme.dialog_surface())
}

fn heading_line(heading: &str, theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(Span::styled(
        heading.to_string(),
        theme.strong(),
    )))
    .style(theme.dialog_surface())
}

fn detail_text(detail: &str, theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Text::from(Line::from(Span::styled(
        detail.to_string(),
        theme.muted(),
    ))))
    .style(theme.dialog_surface())
    .wrap(Wrap { trim: true })
}

/// Labels double as the click targets, so both come from here.
fn action_labels(confirm_label: &str) -> [String; 2] {
    [format!("  {confirm_label}  "), "  Cancel  ".to_string()]
}

fn action_line(confirm_label: &str, selected: ConfirmChoice, theme: Theme) -> Paragraph<'static> {
    let [yes, no] = action_labels(confirm_label);
    Paragraph::new(Line::from(vec![
        choice_button(yes, selected == ConfirmChoice::Yes, theme),
        Span::styled("  ", theme.dialog_surface()),
        choice_button(no, selected == ConfirmChoice::No, theme),
    ]))
    .style(theme.dialog_surface())
}

fn controls_line(theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(vec![
        key_hint("Left", theme),
        Span::styled(" / ", theme.muted()),
        key_hint("Right", theme),
        Span::styled(" select   ", theme.muted()),
        key_hint("Enter", theme),
        Span::styled(" choose   ", theme.muted()),
        key_hint("Y", theme),
        Span::styled("/", theme.muted()),
        key_hint("N", theme),
    ]))
    .style(theme.dialog_surface())
}

fn choice_button(label: String, selected: bool, theme: Theme) -> Span<'static> {
    let style = if selected {
        theme.selected()
    } else {
        theme.button()
    };
    Span::styled(label, style)
}

fn key_hint(label: &'static str, theme: Theme) -> Span<'static> {
    Span::styled(label.to_string(), theme.dialog_key())
}

pub(super) fn dialog_copy(dialog: &ConfirmDialog) -> DialogCopy {
    match dialog {
        ConfirmDialog::ReplaceGoal { objective } => DialogCopy {
            title: "Replace goal".to_string(),
            context: "unfinished goal".to_string(),
            heading: "Replace the current goal?".to_string(),
            detail: format!("Start a new goal with fresh usage accounting: {objective}"),
            confirm_label: "Replace".to_string(),
        },
        ConfirmDialog::Interrupt => DialogCopy {
            title: "Interrupt turn".to_string(),
            context: "running model".to_string(),
            heading: "Stop the current response?".to_string(),
            detail: "Roder will ask the provider to stop this turn. The thread stays open and any partial output remains visible.".to_string(),
            confirm_label: "Interrupt".to_string(),
        },
        ConfirmDialog::Exit => DialogCopy {
            title: "Exit Roder".to_string(),
            context: "terminal session".to_string(),
            heading: "Close the TUI?".to_string(),
            detail: "Roder will leave the alternate screen and return you to the terminal."
                .to_string(),
            confirm_label: "Exit".to_string(),
        },
        ConfirmDialog::ToolApproval {
            tool_name, reason, ..
        } => DialogCopy {
            title: "Approve tool".to_string(),
            context: "tool approval".to_string(),
            heading: format!("Run `{tool_name}`?"),
            detail: reason
                .clone()
                .unwrap_or_else(|| "Roder wants to run a side-effecting tool.".to_string()),
            confirm_label: "Approve".to_string(),
        },
        ConfirmDialog::SwarmPolicySwitch {
            from_mode,
            target_mode,
        } => DialogCopy {
            title: "Agent-swarm policy".to_string(),
            context: "agent-swarm mode".to_string(),
            heading: format!("Switch to {} for the swarm?", policy_mode_name(*target_mode)),
            detail: format!(
                "{} mode approves every side-effecting tool call individually, so each swarm \
                 child would block waiting for you. Switch to {} so the fan-out can run \
                 unattended, or keep {} and approve children yourself.",
                policy_mode_name(*from_mode),
                policy_mode_name(*target_mode),
                policy_mode_name(*from_mode),
            ),
            confirm_label: format!("Switch to {}", policy_mode_name(*target_mode)),
        },
    }
}

/// Short, human-facing policy-mode name used in dialog copy.
fn policy_mode_name(mode: super::PolicyMode) -> &'static str {
    match mode {
        super::PolicyMode::Default => "Approve",
        super::PolicyMode::AcceptAll => "Accept All",
        super::PolicyMode::Bypass => "Bypass",
    }
}

/// Renders the interactive `request_user_input` selection modal: the current
/// question plus its options, with the highlighted option called out and a
/// progress hint when more than one question is pending.
pub(super) fn user_input_editor(question: &UserInputQuestion) -> Option<TextArea<'static>> {
    let input = question.text_input.as_ref()?;
    let mut editor = TextArea::new(input.prefill.split('\n').map(str::to_owned).collect());
    editor.set_placeholder_text(&input.placeholder);
    editor.move_cursor(CursorMove::Bottom);
    editor.move_cursor(CursorMove::End);
    Some(editor)
}

pub(super) fn paste_user_input(state: &mut UserInputDialogState, text: &str) {
    let multiline = state
        .current_question()
        .text_input
        .as_ref()
        .is_some_and(|i| i.multiline);
    if let Some(editor) = state.editor.as_mut() {
        if multiline {
            editor.insert_str(text);
        } else {
            editor.insert_str(text.replace(['\n', '\r'], " "));
        }
    }
}

pub(super) fn text_user_input_action(
    state: &mut UserInputDialogState,
    key: KeyEvent,
) -> UserInputKeyAction {
    let multiline = state
        .current_question()
        .text_input
        .as_ref()
        .is_some_and(|input| input.multiline);
    match key.code {
        KeyCode::Esc => return UserInputKeyAction::Cancel,
        KeyCode::Enter if !multiline || key.modifiers.contains(KeyModifiers::CONTROL) => {
            return UserInputKeyAction::Confirm;
        }
        KeyCode::F(2) if multiline => return UserInputKeyAction::Confirm,
        _ => {}
    }
    if let Some(editor) = state.editor.as_mut() {
        if key.code == KeyCode::Enter {
            editor.insert_newline();
        } else {
            editor.input(key);
        }
        if !multiline && editor.lines().len() > 1 {
            let text = editor.lines().join(" ");
            *editor = TextArea::new(vec![text]);
            editor.move_cursor(CursorMove::End);
        }
    }
    UserInputKeyAction::Ignore
}

pub(super) fn render_user_input_dialog(
    f: &mut Frame<'_>,
    area: Rect,
    state: &UserInputDialogState,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let question = state.current_question();
    // Each option occupies two lines (label + wrapped description); leave room
    // for the context, heading, blank spacer, and controls lines plus borders.
    let option_lines = question.options.len() as u16 * 2;
    let multiline = question
        .text_input
        .as_ref()
        .is_some_and(|input| input.multiline);
    let detail_height = question.question.lines().count().clamp(1, 3) as u16;
    let desired = option_lines + detail_height + if multiline { 10 } else { 6 };
    let height = desired.min(area.height.saturating_sub(2)).max(7);
    let dialog_area = centered_rect(area, dialog_width(area), height);
    let shadow_area = shadow_rect(dialog_area, area);

    f.render_widget(Clear, shadow_area);
    f.render_widget(Paragraph::new("").style(theme.dialog_shadow()), shadow_area);
    f.render_widget(Clear, dialog_area);

    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    let title = if state.questions.len() > 1 {
        format!(
            " Your input ({}/{}) ",
            state.current + 1,
            state.questions.len()
        )
    } else {
        " Your input ".to_string()
    };
    let block = Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .padding(Padding::horizontal(2))
        .title(Span::styled(title, theme.accent()));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(detail_height),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let context = if question.header.trim().is_empty() {
        "model needs your input".to_string()
    } else {
        question.header.clone()
    };
    f.render_widget(context_line(&context, theme), chunks[0]);
    f.render_widget(heading_line(&question.question, theme), chunks[1]);

    if let Some(mut editor) = state.editor.clone() {
        editor.set_style(theme.dialog_surface());
        editor.set_placeholder_style(theme.muted());
        editor.set_cursor_line_style(theme.dialog_surface());
        editor.set_cursor_style(theme.dialog_surface().add_modifier(Modifier::REVERSED));
        f.render_widget(&editor, chunks[2]);
    }

    mouse.modal(
        f,
        dialog_area,
        theme,
        format!("input {} {}", state.request_id, state.current),
        Dismiss::Never,
    );

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut heights = Vec::with_capacity(question.options.len());
    for (index, option) in question.options.iter().enumerate() {
        let first_line = lines.len();
        let selected = index == state.selected;
        let marker = if selected { "›" } else { " " };
        let label_style = if selected {
            theme.accent()
        } else {
            theme.dialog_surface()
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{marker} {}. ", index + 1), theme.accent_soft()),
            Span::styled(option.label.clone(), label_style),
        ]));
        if !option.description.trim().is_empty() {
            lines.push(Line::from(Span::styled(
                format!("    {}", option.description),
                theme.dialog_surface(),
            )));
        }
        heights.push(
            lines[first_line..]
                .iter()
                .map(|line| wrapped_rows(line, chunks[2].width))
                .sum::<u16>(),
        );
    }
    if state.editor.is_none() {
        mouse.list(chunks[2], MenuList::UserInput, 0, heights.len(), |index| {
            heights[index]
        });
        f.render_widget(
            Paragraph::new(Text::from(lines))
                .wrap(Wrap { trim: true })
                .style(theme.dialog_surface()),
            chunks[2],
        );
    }

    let controls = if multiline {
        "Enter newline · F2 send · Esc skip"
    } else if state.editor.is_some() {
        "Enter send · Esc skip"
    } else {
        "↑/↓ move · 1-9 jump · Enter select · Esc skip"
    };
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(controls, theme.muted())))
            .style(theme.dialog_surface()),
        chunks[3],
    );
    for (hint, code) in [
        ("Enter select", KeyCode::Enter),
        ("Enter send", KeyCode::Enter),
        ("F2 send", KeyCode::F(2)),
        ("Esc skip", KeyCode::Esc),
    ] {
        mouse.label(
            f.buffer_mut(),
            chunks[3],
            hint,
            MouseAction::UserInput(code),
        );
    }
}

fn dialog_width(area: Rect) -> u16 {
    let roomy_width = area.width.saturating_sub(4).min(64);
    roomy_width.max(area.width.min(44))
}

fn shadow_rect(dialog_area: Rect, bounds: Rect) -> Rect {
    Rect {
        x: dialog_area.x.saturating_add(2).min(bounds.right()),
        y: dialog_area.y.saturating_add(1).min(bounds.bottom()),
        width: dialog_area.width.min(
            bounds
                .right()
                .saturating_sub(dialog_area.x.saturating_add(2)),
        ),
        height: dialog_area.height.min(
            bounds
                .bottom()
                .saturating_sub(dialog_area.y.saturating_add(1)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_dialog_copy_is_actionable() {
        let copy = dialog_copy(&ConfirmDialog::Interrupt);

        assert_eq!(copy.title, "Interrupt turn");
        assert_eq!(copy.confirm_label, "Interrupt");
        assert!(copy.heading.contains("Stop"));
        assert!(copy.detail.contains("thread stays open"));
    }

    #[test]
    fn swarm_policy_switch_copy_names_both_modes() {
        let copy = dialog_copy(&ConfirmDialog::SwarmPolicySwitch {
            from_mode: super::super::PolicyMode::Default,
            target_mode: super::super::PolicyMode::AcceptAll,
        });

        assert_eq!(copy.title, "Agent-swarm policy");
        assert!(copy.heading.contains("Accept All"));
        assert!(copy.detail.contains("Approve"));
        assert!(copy.detail.contains("Accept All"));
        assert_eq!(copy.confirm_label, "Switch to Accept All");
    }

    #[test]
    fn dialog_width_keeps_margin_when_roomy() {
        assert_eq!(
            dialog_width(Rect::new(0, 0, 118, 40)),
            64,
            "wide terminals should not produce a stretched dialog"
        );
    }

    #[test]
    fn choice_buttons_are_filled_and_mark_the_selection() {
        let theme = Theme::for_terminal();
        let button = |selected| choice_button("  Exit  ".into(), selected, theme).style;
        assert_eq!(button(true), theme.selected());
        assert_eq!(button(false), theme.button());
        assert_ne!(button(true), button(false));
    }

    #[test]
    fn shadow_stays_inside_bounds() {
        let bounds = Rect::new(0, 0, 20, 8);
        let shadow = shadow_rect(Rect::new(2, 2, 16, 5), bounds);

        assert_eq!(shadow, Rect::new(4, 3, 16, 5));
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) enum ConfirmDialog {
    ReplaceGoal {
        objective: String,
    },
    Interrupt,
    Exit,
    ToolApproval {
        turn_id: String,
        approval_id: String,
        tool_name: String,
        reason: Option<String>,
    },
    /// Offered when agent-swarm mode is enabled from an approval-gating policy
    /// mode (`Default`): every swarm child tool call would otherwise
    /// block on a separate approval. Confirming switches to `target_mode`
    /// (a non-gating mode) so the fan-out can run unattended.
    SwarmPolicySwitch {
        from_mode: super::PolicyMode,
        target_mode: super::PolicyMode,
    },
}
