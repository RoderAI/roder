use ratatui::widgets::Padding;
use roder_protocol::{
    BackendTerminalCommand, BackendTerminalFrame, BackendTerminalInput, ThreadTerminalAck,
    ThreadTerminalInputParams, ThreadTerminalReadParams,
};

use super::mouse_layer::{Dismiss, MouseAction, MouseLayer};
use super::*;

pub(super) fn native_command(name: &str) -> Option<BackendTerminalCommand> {
    match name {
        "workflows" => Some(BackendTerminalCommand::Workflows),
        "agents" | "subagents" | "tasks" => Some(BackendTerminalCommand::Tasks),
        _ => None,
    }
}

pub(super) fn add_commands(catalog: &mut Vec<CommandDescriptor>) {
    for name in ["workflows", "tasks", "agents", "subagents"] {
        catalog.retain(|entry| entry.name != name);
        catalog.push(CommandDescriptor {
            name: name.into(),
            description: Some(
                if name == "workflows" {
                    "Open Claude Code's dynamic workflows."
                } else {
                    "Open Claude Code's background tasks and subagents."
                }
                .into(),
            ),
            argument_hint: None,
            source: "Claude Code".into(),
            model: None,
            agent: None,
            has_shell_includes: false,
            has_url_includes: false,
            workflow: false,
        });
    }
    catalog.sort_by(|a, b| a.name.cmp(&b.name));
}

pub(super) struct Menu {
    command: BackendTerminalCommand,
    arguments: String,
    submitted: bool,
    opened: bool,
    next_poll: Instant,
    frame: Option<BackendTerminalFrame>,
}

impl Menu {
    pub(super) fn native(&self) -> NativePanel {
        let description = self
            .frame
            .as_ref()
            .map(|f| panel_lines(f, self.command).join("\n"))
            .unwrap_or_else(|| "Opening Claude Code…".into());
        NativePanel::new(
            format!("Claude Code · {}", self.command.slash_command()),
            description,
            [],
            usize::MAX,
        )
        .keys(&[
            ("Previous", KeyCode::Up),
            ("Next", KeyCode::Down),
            ("Open selected", KeyCode::Enter),
        ])
    }
    pub(super) fn render(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        theme: Theme,
        mouse: &mut MouseLayer,
    ) {
        let title = match self.command {
            BackendTerminalCommand::Workflows => " Claude Code workflows ",
            BackendTerminalCommand::Tasks => " Claude Code subagents ",
        };
        let lines = self
            .frame
            .as_ref()
            .map(|frame| panel_lines(frame, self.command))
            .unwrap_or_default();
        let lines = if lines.is_empty() {
            vec![Line::styled("Opening Claude Code…", theme.muted())]
        } else {
            lines
                .iter()
                .map(|line| Line::from(line.strip_prefix("  ").unwrap_or(line)))
                .collect()
        };
        let width = lines.iter().map(Line::width).max().unwrap_or_default();
        let area = centered_rect(
            area,
            ((width + 4).clamp(48, 104) as u16).min(area.width.saturating_sub(2)),
            ((lines.len() + 2).min(34) as u16).min(area.height.saturating_sub(2)),
        );
        // Use the existing #dialog styles for the native menu surface.
        let block = Block::default()
            .title(Span::styled(title, theme.accent()))
            .borders(if theme.borders_visible {
                Borders::ALL
            } else {
                Borders::NONE
            })
            .border_type(theme.border_type)
            .border_style(theme.dialog())
            .padding(Padding::horizontal(1))
            .style(theme.dialog_surface());
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), area);
        // Claude Code draws these rows, so Roder only knows how to close and scroll them.
        mouse.modal(
            f,
            area,
            theme,
            "claude menu",
            Dismiss::Button(MouseAction::key(KeyCode::Esc)),
        );
    }
}

fn panel_lines(frame: &BackendTerminalFrame, command: BackendTerminalCommand) -> &[String] {
    let mut lines = frame.lines.as_slice();
    let heading = match command {
        BackendTerminalCommand::Workflows => "Dynamic workflows",
        BackendTerminalCommand::Tasks => "Background",
    };
    if let Some(start) = lines.iter().rposition(|line| line.trim() == heading) {
        lines = &lines[start..];
    } else if let Some(echo) = lines.iter().rposition(|line| {
        line.trim_start()
            .strip_prefix('❯')
            .is_some_and(|line| line.trim_start().starts_with(command.slash_command()))
    }) {
        lines = &lines[echo + 1..];
        if let Some(rule) = lines
            .iter()
            .position(|line| line.starts_with("────") || line.starts_with("▔▔▔"))
        {
            lines = if frame.ready_for_turn {
                &lines[..rule]
            } else {
                &lines[rule + 1..]
            };
        }
    } else if frame.ready_for_turn {
        return &[];
    }
    let Some(start) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return &[];
    };
    let end = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .unwrap_or(start);
    &lines[start..=end]
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn open_claude_menu(&mut self, command: BackendTerminalCommand, arguments: String) {
        if self.active_turn_id.is_some() || !self.pending_turn_requests.is_empty() {
            self.record_error("Finish the current Claude Code turn to open its menu.".into());
            return;
        }
        self.claude_menu = Some(Menu {
            command,
            arguments,
            submitted: false,
            opened: false,
            next_poll: Instant::now(),
            frame: None,
        });
    }

    pub(super) async fn poll_claude_menu(&mut self, now: Instant) -> bool {
        let Some(menu) = self
            .claude_menu
            .as_ref()
            .filter(|menu| now >= menu.next_poll)
        else {
            return false;
        };
        let frame = self
            .claude_menu_request::<BackendTerminalFrame>(
                "thread/terminal/read",
                ThreadTerminalReadParams {
                    thread_id: self.thread_id.clone(),
                },
            )
            .await;
        let result: anyhow::Result<(BackendTerminalFrame, bool)> = async {
            let frame = frame?;
            anyhow::ensure!(!frame.closed, "Claude Code exited");
            let submit = !menu.submitted && frame.ready_for_turn;
            if submit {
                self.claude_menu_input(BackendTerminalInput::Command {
                    command: menu.command,
                    arguments: menu.arguments.clone(),
                })
                .await?;
            }
            Ok((frame, submit))
        }
        .await;
        match result {
            Ok((frame, submit)) => {
                let menu = self
                    .claude_menu
                    .as_mut()
                    .expect("menu remains open during poll");
                if menu.opened && frame.ready_for_turn {
                    self.claude_menu = None;
                    return true;
                }
                menu.opened |= menu.submitted && !frame.ready_for_turn;
                menu.submitted |= submit;
                menu.next_poll = now + Duration::from_millis(110);
                let changed = menu.frame.as_ref() != Some(&frame);
                menu.frame = Some(frame);
                changed
            }
            Err(error) => {
                self.claude_menu = None;
                self.record_error(format!("Claude Code menu: {error}"));
                true
            }
        }
    }

    pub(super) async fn handle_claude_menu_key(&mut self, key: KeyEvent) {
        let Some(menu) = &self.claude_menu else {
            return;
        };
        if key.code == KeyCode::Esc && !menu.submitted {
            self.claude_menu = None;
            return;
        }
        let dismiss_inline = key.code == KeyCode::Esc
            && menu
                .frame
                .as_ref()
                .is_some_and(|frame| frame.ready_for_turn);
        if let Some(input) = key_input(key)
            && let Err(error) = self.claude_menu_input(input).await
        {
            self.claude_menu = None;
            self.record_error(format!("Claude Code menu: {error}"));
        } else if dismiss_inline {
            self.claude_menu = None;
        }
    }

    pub(super) async fn paste_claude_menu(&mut self, text: String) {
        if let Err(error) = self
            .claude_menu_input(BackendTerminalInput::Paste {
                text: text.replace("\r\n", "\n").replace('\r', "\n"),
            })
            .await
        {
            self.record_error(format!("Claude Code menu: {error}"));
        }
    }

    async fn claude_menu_input(&self, input: BackendTerminalInput) -> anyhow::Result<()> {
        let _: ThreadTerminalAck = self
            .claude_menu_request(
                "thread/terminal/input",
                ThreadTerminalInputParams {
                    thread_id: self.thread_id.clone(),
                    input,
                },
            )
            .await?;
        Ok(())
    }

    async fn claude_menu_request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: impl serde::Serialize,
    ) -> anyhow::Result<T> {
        decode_response(
            self.client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(serde_json::json!(method)),
                    method: method.into(),
                    params: Some(serde_json::to_value(params)?),
                })
                .await,
        )
    }
}

fn key_input(event: KeyEvent) -> Option<BackendTerminalInput> {
    let key = match event.code {
        KeyCode::Char(ch)
            if event.modifiers.contains(KeyModifiers::CONTROL) && ch.is_ascii_alphabetic() =>
        {
            return Some(BackendTerminalInput::Key {
                key: format!("C-{ch}"),
            });
        }
        KeyCode::Char(ch)
            if !event
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::META) =>
        {
            return Some(BackendTerminalInput::Text {
                text: ch.to_string(),
            });
        }
        KeyCode::Enter => "Enter",
        KeyCode::Esc => "Escape",
        KeyCode::Up => "Up",
        KeyCode::Down => "Down",
        KeyCode::Left => "Left",
        KeyCode::Right => "Right",
        KeyCode::PageUp => "PPage",
        KeyCode::PageDown => "NPage",
        KeyCode::Backspace => "BSpace",
        KeyCode::Delete => "Delete",
        KeyCode::Tab => "Tab",
        KeyCode::BackTab => "BTab",
        _ => return None,
    };
    Some(BackendTerminalInput::Key {
        key: key.to_owned(),
    })
}
