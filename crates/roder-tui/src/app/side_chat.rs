//! `/side`: a temporary chat about the current conversation, in a panel over
//! the transcript. The main thread keeps running and never sees it, and
//! closing the panel deletes it.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use ratatui::widgets::{Block, Borders};
use roder_protocol::{ThreadSideEndResult, ThreadSideStartResult, TurnStartResult};
use tokio::task::JoinHandle;

use super::agent_activity::{paint_timeline, record_timeline_event};
use super::mouse_layer::{Dismiss, MouseAction, MouseLayer};
use super::rpc::thread_request;
use super::*;

/// Below this the panel covers the transcript instead of sitting beside it.
const SPLIT_WIDTH: u16 = 120;
const MAX_INPUT_ROWS: u16 = 6;
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

enum Request {
    Start(JoinHandle<anyhow::Result<String>>),
    Send(JoinHandle<anyhow::Result<()>>),
}

impl Request {
    fn is_finished(&self) -> bool {
        match self {
            Self::Start(handle) => handle.is_finished(),
            Self::Send(handle) => handle.is_finished(),
        }
    }
}

struct SideChat {
    parent: String,
    /// Known once the server has copied the conversation.
    thread: Option<String>,
    request: Option<Request>,
    unsent: VecDeque<String>,
    answering: bool,
    timeline: TimelineState,
    input: TextArea<'static>,
}

#[derive(Default)]
pub(super) struct SideChats {
    open: Option<SideChat>,
    /// Every side thread so far. Late events from a closed one must not reach
    /// the agent list.
    threads: HashSet<String>,
    closing: Vec<JoinHandle<()>>,
}

impl SideChats {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn owns(&self, thread_id: &str) -> bool {
        self.threads.contains(thread_id)
    }

    pub(super) fn is_live(&self) -> bool {
        self.has_visible_animation() || self.open.as_ref().is_some_and(SideChat::is_busy)
    }

    pub(super) fn has_visible_animation(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|chat| chat.timeline.has_streaming_animation())
    }

    /// Returns true for events that belong to a side chat.
    pub(super) fn record(&mut self, event: &RoderEvent) -> bool {
        let Some(id) = event.thread_id().filter(|id| self.owns(id)) else {
            return false;
        };
        if let Some(chat) = self
            .open
            .as_mut()
            .filter(|chat| chat.thread.as_ref() == Some(id))
        {
            match event {
                RoderEvent::TurnStarted(_) => chat.answering = true,
                RoderEvent::TurnCompleted(_)
                | RoderEvent::TurnFailed(_)
                | RoderEvent::TurnInterrupted(_) => {
                    chat.answering = false;
                    record_timeline_event(&mut chat.timeline, event);
                }
                _ => record_timeline_event(&mut chat.timeline, event),
            }
        }
        true
    }

    pub(super) fn paste(&mut self, text: &str) {
        if let Some(chat) = &mut self.open {
            chat.input
                .insert_str(text.replace("\r\n", "\n").replace('\r', "\n"));
        }
    }

    pub(super) fn scrolling_timeline(&mut self) -> Option<&mut TimelineState> {
        self.open.as_mut().map(|chat| &mut chat.timeline)
    }

    pub(super) fn scroll(&mut self, mouse: MouseEvent) {
        if let Some(chat) = &mut self.open {
            chat.timeline.handle_mouse(mouse);
        }
    }

    fn close(&mut self, client: &impl AppClient) {
        let Some(chat) = self.open.take() else {
            return;
        };
        self.closing.retain(|task| !task.is_finished());
        if chat.thread.is_none() && chat.request.is_none() {
            return;
        }
        let client = client.clone();
        self.closing.push(tokio::spawn(async move {
            // Let a request in flight land first, or it would outlive the panel.
            let thread = match chat.request {
                Some(Request::Start(start)) => start.await.ok().and_then(Result::ok),
                Some(Request::Send(send)) => {
                    let _ = send.await;
                    chat.thread
                }
                None => chat.thread,
            };
            if let Some(id) = thread {
                let _: anyhow::Result<ThreadSideEndResult> = thread_request(
                    &client,
                    "thread/side/end",
                    serde_json::json!({ "threadId": id }),
                )
                .await;
            }
        }));
    }
}

impl SideChat {
    fn is_busy(&self) -> bool {
        self.answering || self.request.is_some()
    }

    /// Start the thread on the first question, then send one question at a time.
    fn advance(&mut self, client: &impl AppClient) {
        if self.request.is_some() || self.unsent.is_empty() {
            return;
        }
        let client = client.clone();
        self.request = Some(match &self.thread {
            None => {
                let params = serde_json::json!({ "threadId": self.parent });
                Request::Start(tokio::spawn(async move {
                    let started: ThreadSideStartResult =
                        thread_request(&client, "thread/side/start", params).await?;
                    Ok(started.thread.id)
                }))
            }
            Some(thread_id) => {
                let text = self.unsent.pop_front().unwrap_or_default();
                let params = serde_json::json!({
                    "threadId": thread_id,
                    "input": pending_turn_input(text, Vec::new()),
                });
                Request::Send(tokio::spawn(async move {
                    thread_request::<TurnStartResult>(&client, "turn/start", params).await?;
                    Ok(())
                }))
            }
        });
    }

    fn fail(&mut self, error: impl std::fmt::Display) {
        self.unsent.clear();
        self.answering = false;
        self.timeline.push_error(error.to_string());
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn run_side_slash_command(&mut self, question: &str) {
        if self.agent_backend != AgentBackendChoice::Roder {
            self.timeline.push_system(format!(
                "Side chats need the Roder backend. This thread uses {}.",
                self.agent_backend.id()
            ));
            return;
        }
        let mut input = composer_textarea(self.theme);
        input.remove_block();
        input.set_min_rows(1);
        input.set_max_rows(MAX_INPUT_ROWS);
        input.set_placeholder_text("Ask a side question");
        self.side_chat.close(&self.client);
        self.side_chat.open = Some(SideChat {
            parent: self.focused_thread_id().to_owned(),
            thread: None,
            request: None,
            unsent: VecDeque::new(),
            answering: false,
            timeline: TimelineState::new(self.scroll_settings, self.timeline_settings),
            input,
        });
        self.send_side_message(question);
        self.push_event("side chat opened".into());
    }

    fn send_side_message(&mut self, text: &str) {
        let text = text.trim();
        let Some(chat) = self.side_chat.open.as_mut().filter(|_| !text.is_empty()) else {
            return;
        };
        chat.timeline.flush_streaming_animation();
        chat.timeline.push_user(text);
        chat.timeline.follow_latest();
        chat.answering = true;
        chat.unsent.push_back(text.to_owned());
        chat.advance(&self.client);
    }

    pub(super) fn handle_side_chat_key(&mut self, key: KeyEvent) {
        let Some(chat) = &mut self.side_chat.open else {
            return;
        };
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) | (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                self.side_chat.close(&self.client);
                self.push_event("side chat closed".into());
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                let text = composer_text(&chat.input);
                if !text.trim().is_empty() {
                    chat.input.select_all();
                    chat.input.cut();
                    self.send_side_message(&text);
                }
            }
            (KeyCode::Char('j'), KeyModifiers::CONTROL) | (KeyCode::Enter, _) => {
                chat.input.insert_newline();
            }
            (KeyCode::PageUp | KeyCode::PageDown, _) => {
                chat.timeline.handle_key(key);
            }
            _ => {
                chat.input.input(key);
            }
        }
    }

    pub(super) async fn poll_side_chat(&mut self) -> bool {
        let Some(chat) = &mut self.side_chat.open else {
            return false;
        };
        let Some(request) = chat.request.take_if(|request| request.is_finished()) else {
            return false;
        };
        let failed = match request {
            Request::Start(start) => match start.await {
                Ok(Ok(id)) => {
                    self.side_chat.threads.insert(id.clone());
                    chat.thread = Some(id);
                    None
                }
                Ok(Err(error)) => Some(error.to_string()),
                Err(error) => Some(error.to_string()),
            },
            Request::Send(send) => match send.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(error) => Some(error.to_string()),
            },
        };
        if let Some(error) = failed {
            chat.fail(error);
        }
        chat.advance(&self.client);
        true
    }

    /// Delete side threads before the process that owns them can exit.
    pub(super) async fn finish_side_chats(&mut self) {
        self.side_chat.close(&self.client);
        let closing = std::mem::take(&mut self.side_chat.closing);
        let _ = tokio::time::timeout(EXIT_TIMEOUT, async {
            for task in closing {
                let _ = task.await;
            }
        })
        .await;
    }

    pub(super) fn render_side_chat(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let Some(chat) = &mut self.side_chat.open else {
            return;
        };
        let area = if area.width >= SPLIT_WIDTH {
            Rect {
                x: area.x + area.width / 2,
                width: area.width - area.width / 2,
                ..area
            }
        } else {
            area
        };
        let title = if chat.is_busy() {
            let spinner = event_loop::spinner_frame(self.working_spinner, self.animation_frame);
            format!(" Side chat {spinner} ")
        } else {
            " Side chat ".into()
        };
        let block = Block::default()
            .borders(if self.theme.borders_visible {
                Borders::ALL
            } else {
                Borders::TOP | Borders::BOTTOM
            })
            .border_type(self.theme.border_type)
            .style(self.theme.dialog_surface())
            .border_style(self.theme.dialog())
            .title(title)
            .title_bottom(" Enter send · PgUp/PgDn scroll · Esc close and discard ");
        let inner = block.inner(area).inner(ratatui::layout::Margin::new(1, 0));
        f.render_widget(Clear, area);
        f.render_widget(block, area);
        let rows = chat.input.measure(inner.width).preferred_rows;
        let [transcript, rule, input] = Layout::vertical([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(rows.clamp(1, MAX_INPUT_ROWS)),
        ])
        .areas(inner);
        if chat.timeline.is_empty() {
            f.render_widget(
                Paragraph::new(
                    "Ask about this conversation without interrupting it. The side chat can read \
                     files and search, but not change anything.",
                )
                .style(self.theme.muted())
                .wrap(Wrap { trim: false }),
                transcript,
            );
        } else {
            paint_timeline(
                f,
                transcript,
                self.theme,
                self.animation_frame,
                &mut chat.timeline,
            );
        }
        f.render_widget(
            Block::default()
                .borders(Borders::TOP)
                .border_style(self.theme.muted()),
            rule,
        );
        f.render_widget(&chat.input, input);
        mouse.modal(
            f,
            area,
            self.theme,
            "side chat",
            Dismiss::Button(MouseAction::key(KeyCode::Esc)),
        );
        if area.height > 0 {
            let hints = Rect::new(area.x, area.bottom() - 1, area.width, 1);
            mouse.keys(
                f.buffer_mut(),
                hints,
                &[
                    ("Enter send", KeyCode::Enter),
                    ("Esc close and discard", KeyCode::Esc),
                ],
            );
        }
    }
}
