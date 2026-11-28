use crossterm::event::{EventStream, KeyEvent};
use futures::StreamExt;
use roder_protocol::{
    BackendTerminalFrame, BackendTerminalInput, ThreadTerminalAck, ThreadTerminalInputParams,
    ThreadTerminalReadParams, ThreadTerminalResizeParams,
};
use serde_json::json;

use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(super) async fn run_backend_terminal(
        &mut self,
        options: TuiRunOptions,
    ) -> anyhow::Result<()> {
        // The backend pane has already started. Enter raw mode without the
        // normal outer-tmux respawn, which would orphan the backend.
        let mut terminal = TerminalSession::enter_existing_pane()?;
        let mut input = EventStream::new();
        let mut refresh = tokio::time::interval(Duration::from_millis(110));
        refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = None;
        let mut last_size = None;
        let mut needs_redraw = true;
        let mut input_error = None;

        loop {
            tokio::select! {
                _ = refresh.tick() => {
                    let size = terminal.terminal_mut().size()?;
                    let dimensions = (size.width.clamp(20, 400), size.height.saturating_sub(1).clamp(8, 200));
                    if last_size != Some(dimensions) {
                        let _: ThreadTerminalAck = self.terminal_request(
                            "thread/terminal/resize",
                            ThreadTerminalResizeParams {
                                thread_id: self.thread_id.clone(),
                                columns: dimensions.0,
                                rows: dimensions.1,
                            },
                        ).await?;
                        last_size = Some(dimensions);
                        needs_redraw = true;
                    }
                    let frame: BackendTerminalFrame = self.terminal_request(
                        "thread/terminal/read", ThreadTerminalReadParams { thread_id: self.thread_id.clone() },
                    ).await?;
                    needs_redraw |= last_frame.as_ref() != Some(&frame);
                    last_frame = Some(frame);
                }
                event = input.next() => {
                    let Some(event) = event else { break };
                    let input = match event? {
                        Event::Key(key) if should_handle_key_event(key) => {
                            if key.code == KeyCode::F(12) && key.modifiers.is_empty() { break; }
                            if self.handle_backend_terminal_menu(key) {
                                if self.requested_agent_backend.is_some() { break; }
                                needs_redraw = true;
                                continue;
                            }
                            terminal_key(key)
                        }
                        Event::Paste(text) if !self.show_provider_popup => Some(BackendTerminalInput::Paste {
                            text: text.replace("\r\n", "\n").replace('\r', "\n"),
                        }),
                        _ => None,
                    };
                    if let Some(input) = input
                        && !last_frame.as_ref().is_some_and(|frame| frame.closed)
                    {
                        let result: anyhow::Result<ThreadTerminalAck> = self.terminal_request(
                            "thread/terminal/input",
                            ThreadTerminalInputParams { thread_id: self.thread_id.clone(), input },
                        ).await;
                        input_error = result.err().map(|error| error.to_string());
                        needs_redraw = true;
                    }
                }
            }

            if needs_redraw {
                terminal.terminal_mut().draw(|f| {
                    self.render_backend_terminal(f, last_frame.as_ref(), input_error.as_deref());
                    if options.record_ui_frames
                        && let Some(recorder) = &options.transcript_recorder
                    {
                        let frame = frame_snapshot::recorded_frame(f.buffer_mut(), true);
                        let (seq, at_ms) = recorder.next_seq_at_ms();
                        let _ = recorder.push(ApiTranscriptRecord::UiFrame { seq, at_ms, frame });
                    }
                })?;
                needs_redraw = false;
            }
        }
        terminal.restore()
    }

    async fn terminal_request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: impl serde::Serialize,
    ) -> anyhow::Result<T> {
        decode_response(
            self.client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(json!(method)),
                    method: method.into(),
                    params: Some(serde_json::to_value(params)?),
                })
                .await,
        )
    }

    fn handle_backend_terminal_menu(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::F(10) && key.modifiers.is_empty() {
            self.show_provider_popup = !self.show_provider_popup;
            if self.show_provider_popup {
                self.open_agent_backend_submenu();
            }
            return true;
        }
        if !self.show_provider_popup {
            return false;
        }

        let current = self.provider_state.selected().unwrap_or(0);
        match key.code {
            KeyCode::Esc => self.show_provider_popup = false,
            KeyCode::Up if current > 0 => self.select_provider_menu_index(Some(current - 1)),
            KeyCode::Down if current + 1 < self.provider_menu_items.len() => {
                self.select_provider_menu_index(Some(current + 1));
            }
            KeyCode::Enter => match self.provider_menu_items.get(current) {
                Some(ProviderMenuItem::AgentBackend { choice, .. }) => {
                    self.request_agent_backend_switch(*choice);
                }
                Some(ProviderMenuItem::Back) => self.show_provider_popup = false,
                _ => {}
            },
            _ => {}
        }
        true
    }

    fn render_backend_terminal(
        &mut self,
        f: &mut Frame<'_>,
        frame: Option<&BackendTerminalFrame>,
        error: Option<&str>,
    ) {
        let area = f.area();
        if area.is_empty() {
            return;
        }
        let screen = Rect {
            height: area.height - 1,
            ..area
        };
        let status = Rect {
            y: area.y + screen.height,
            height: 1,
            ..area
        };
        if let Some(frame) = frame {
            let lines = frame
                .lines
                .iter()
                .map(|line| Line::from(line.as_str()))
                .collect::<Vec<_>>();
            f.render_widget(
                Paragraph::new(lines).style(Style::default().fg(self.theme.text)),
                screen,
            );
            if let Some(cursor) = &frame.cursor
                && !self.show_provider_popup
                && cursor.column < screen.width
                && cursor.row < screen.height
            {
                f.set_cursor_position((screen.x + cursor.column, screen.y + cursor.row));
            }
        }
        let status_text = error.map(str::to_owned).unwrap_or_else(|| {
            if let Some(frame) = frame.filter(|frame| frame.closed) {
                match frame.exit_code {
                    Some(code) => format!("Claude Code exited ({code})   F10 Backends   F12 Close"),
                    None => "Claude Code exited   F10 Backends   F12 Close".into(),
                }
            } else {
                "Roder · Claude Code   F10 Backends   F12 Close".into()
            }
        });
        f.render_widget(
            Paragraph::new(status_text).style(Style::default().fg(if error.is_some() {
                self.theme.error
            } else {
                self.theme.muted
            })),
            status,
        );
        if self.show_provider_popup {
            self.render_provider_popup(f, area);
        }
    }
}

fn terminal_key(key: KeyEvent) -> Option<BackendTerminalInput> {
    let modifiers = key.modifiers;
    if let KeyCode::Char(ch) = key.code
        && !modifiers.intersects(
            KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::META,
        )
    {
        return Some(BackendTerminalInput::Text {
            text: ch.to_string(),
        });
    }
    if modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::META | KeyModifiers::HYPER) {
        return None;
    }
    let base = match key.code {
        KeyCode::Char(ch) if ch.is_ascii_graphic() => ch.to_string(),
        KeyCode::Char(' ') => "Space".into(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Esc => "Escape".into(),
        KeyCode::Backspace => "BSpace".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::BackTab => "BTab".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PPage".into(),
        KeyCode::PageDown => "NPage".into(),
        KeyCode::Insert => "Insert".into(),
        KeyCode::Delete => "Delete".into(),
        KeyCode::F(number @ 1..=12) => format!("F{number}"),
        _ => return None,
    };
    let mut name = String::new();
    for (modifier, prefix) in [
        (KeyModifiers::CONTROL, "C-"),
        (KeyModifiers::ALT, "M-"),
        (KeyModifiers::SHIFT, "S-"),
    ] {
        if modifiers.contains(modifier)
            && !(modifier == KeyModifiers::SHIFT && key.code == KeyCode::BackTab)
        {
            name.push_str(prefix);
        }
    }
    name.push_str(&base);
    Some(BackendTerminalInput::Key { key: name })
}
