use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::ensure;
use roder_api::backend::{
    AgentBackendSession, BackendEvent, BackendHistoryItem, BackendHistoryTurn,
    BackendTerminalFrame, BackendTerminalInput, BackendThreadSnapshot,
};
use roder_api::catalog::{
    DEFAULT_CONTEXT_WINDOW, PROVIDER_CLAUDE_CODE, effective_model_context_window,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::UserMessage;
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::time::{Interval, MissedTickBehavior};
use uuid::Uuid;

use crate::hooks;
use crate::pane::{Pane, validate_text};
use crate::store::{NativeSession, Record, Store, read_json};

mod requests;
mod screen;
#[cfg(all(test, unix))]
#[path = "session/tests.rs"]
mod tests;
mod turn;
use requests::{Request, permission_mode};
use screen::{Composer, trust_selection};
use turn::ActiveTurn;

pub(crate) struct Session {
    pane: Pane,
    cli: PathBuf,
    store: Arc<Store>,
    record: Record,
    _lock: File,
    id: String,
    mode: PolicyMode,
    /// Window the running CLI was started with, and the one to use next.
    launched_window: u32,
    context_window: u32,
    history: Vec<BackendHistoryTurn>,
    turn: Option<ActiveTurn>,
    events: VecDeque<BackendEvent>,
    requests: HashMap<String, Request>,
    poll: Interval,
}

/// Used until the host sends a budget. CLI-only model names are not catalogued.
fn default_context_window(model: &str) -> u32 {
    effective_model_context_window(PROVIDER_CLAUDE_CODE, model, None)
        .unwrap_or(DEFAULT_CONTEXT_WINDOW)
}

#[derive(Deserialize)]
struct Prompt {
    prompt: String,
}

impl Session {
    pub fn start(
        store: Arc<Store>,
        mut record: Record,
        lock: File,
        cli: &Path,
        mode: PolicyMode,
    ) -> anyhow::Result<Self> {
        let history = store.history(record.id)?;
        let context_window = default_context_window(&record.model);
        let pane = Self::launch_pane(cli, &record, mode, context_window)?;
        record.updated_at = now();
        store.save(&record)?;
        let mut poll = tokio::time::interval(Duration::from_millis(110));
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Ok(Self {
            pane,
            cli: cli.to_owned(),
            store,
            id: record.id.to_string(),
            record,
            _lock: lock,
            mode,
            launched_window: context_window,
            context_window,
            history,
            turn: None,
            events: VecDeque::new(),
            requests: HashMap::new(),
            poll,
        })
    }

    fn launch_pane(
        cli: &Path,
        record: &Record,
        mode: PolicyMode,
        context_window: u32,
    ) -> anyhow::Result<Pane> {
        let native = record
            .native
            .as_ref()
            .filter(|native| native.transcript_path.is_file());
        let session_id = native
            .map_or_else(Uuid::new_v4, |native| native.session_id)
            .to_string();
        let flag = if native.is_some() {
            "--resume"
        } else {
            "--session-id"
        };
        Pane::start(
            cli,
            record,
            permission_mode(mode),
            (flag, &session_id),
            &hooks::settings(),
            context_window,
        )
    }

    fn refresh_record(&mut self) -> anyhow::Result<()> {
        let directory = self.pane.state_dir();
        let native = read_json::<NativeSession>(&directory.join("session.json")).ok();
        let mut changed = false;
        if native.is_some() && self.record.native != native {
            self.record.native = native;
            changed = true;
        }
        if self.record.preview.is_empty()
            && let Ok(Prompt { prompt }) = read_json(&directory.join("prompt.json"))
        {
            self.record.preview = preview(&prompt);
            changed = true;
        }
        if changed {
            self.record.updated_at = now();
            self.store.save(&self.record)?;
        }
        Ok(())
    }

    fn finish(&mut self, status: &str) {
        if let Some(mut turn) = self.turn.take() {
            let transcript = self
                .record
                .native
                .as_ref()
                .map(|session| session.transcript_path.as_path());
            turn.observe_usage(transcript, &mut self.events);
            self.drain_requests();
            turn.close(status);
            let id = turn.history.id.clone();
            let persisted = self.store.save_turn(self.record.id, &turn.history);
            self.history.push(turn.history);
            self.events.push_back(BackendEvent::TurnFinished {
                turn_id: id,
                status: persisted.map_or_else(
                    |err| format!("could not save Claude Code turn: {err}"),
                    |()| status.into(),
                ),
            });
        }
    }

    async fn observe(&mut self) -> anyhow::Result<BackendTerminalFrame> {
        let mut frame = self.pane.frame()?;
        self.refresh_record()?;
        self.observe_hooks()?;
        let screen = Composer::from_frame(&frame);
        let transcript = self
            .record
            .native
            .as_ref()
            .map(|session| session.transcript_path.as_path());
        if let Some(turn) = self.turn.as_mut() {
            turn.observe_usage(transcript, &mut self.events);
            if frame.closed {
                self.finish("Claude Code exited during the turn");
            } else if turn.pending_prompt.is_some() {
                if screen.ready && screen.empty {
                    let prompt = turn.pending_prompt.take().expect("queued prompt");
                    turn.admitted(&frame, transcript);
                    if let Err(err) = self.pane.submit(&prompt).await {
                        self.finish(&format!("could not send the Claude Code prompt: {err}"));
                    }
                } else if trust_selection(&frame).is_some() {
                    if !self
                        .requests
                        .values()
                        .any(|request| matches!(request, Request::Trust))
                    {
                        let request_id = Uuid::new_v4().to_string();
                        self.requests.insert(request_id.clone(), Request::Trust);
                        self.events.push_back(BackendEvent::Approval {
                            request_id,
                            description: format!(
                                "Trust this workspace in Claude Code?\n\n{}",
                                self.record.cwd.display()
                            ),
                        });
                    }
                } else if turn.started.elapsed() > Duration::from_secs(20)
                    && self.requests.is_empty()
                {
                    self.finish("Claude Code's composer is unavailable. Complete Claude Code setup or sign in with claude auth login.");
                }
            } else if let Some(status) = turn.check_completion(&frame, &screen, &mut self.events) {
                self.finish(&status);
            }
        }
        frame.ready_for_turn = screen.ready && screen.empty && self.turn.is_none();
        Ok(frame)
    }
}

#[async_trait::async_trait]
impl AgentBackendSession for Session {
    fn thread_id(&self) -> &str {
        &self.id
    }
    fn model(&self) -> &str {
        &self.record.model
    }
    fn reasoning(&self) -> &str {
        self.record.effort.as_deref().unwrap_or("auto")
    }

    fn snapshot(&self) -> BackendThreadSnapshot {
        BackendThreadSnapshot {
            turns: self.history.clone(),
            ..self.record.snapshot()
        }
    }

    /// The CLI reads its window at startup, so a change restarts it with the
    /// next turn, together with any model change.
    async fn set_context_budget(&mut self, window: u32, _: u32) -> anyhow::Result<()> {
        self.context_window = window;
        Ok(())
    }

    async fn select_model(
        &mut self,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<()> {
        let mut next = self.record.clone();
        if let Some(model) = model {
            next.model = crate::normalize_claude_model_id(&model)?;
            ensure!(!next.model.is_empty(), "Claude Code model is empty");
            if next.model != self.record.model {
                // The previous model may support efforts this one does not.
                next.effort = None;
            }
        }
        if let Some(reasoning) = reasoning {
            ensure!(
                reasoning == "auto" || crate::catalog::EFFORTS.contains(&reasoning.as_str()),
                "unsupported Claude Code effort {reasoning:?}"
            );
            next.effort = (reasoning != "auto").then_some(reasoning);
        }
        if next.model == self.record.model
            && next.effort == self.record.effort
            && self.context_window == self.launched_window
        {
            return Ok(());
        }
        ensure!(
            self.turn.is_none(),
            "finish the current Claude Code turn before changing its model or effort"
        );
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let (frame, composer) = loop {
            let frame = self.observe().await?;
            let composer = Composer::from_frame(&frame);
            if frame.closed
                || composer.ready
                || composer.busy
                || !self.requests.is_empty()
                || self.record.native.is_none() && self.history.is_empty()
                || tokio::time::Instant::now() >= deadline
            {
                break (frame, composer);
            }
            // A saved thread can be reconnecting while the picker is open.
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        ensure!(
            self.requests.is_empty()
                && !composer.busy
                && (composer.ready && composer.empty
                    || frame.closed
                    || self.record.native.is_none() && self.history.is_empty() && !composer.ready),
            "finish the Claude Code dialog or clear its draft before changing model or effort"
        );
        next.native = self.record.native.clone();
        next.updated_at = now();
        self.pane.stop().await?;
        match Self::launch_pane(&self.cli, &next, self.mode, self.context_window).and_then(|pane| {
            self.store.save(&next)?;
            Ok(pane)
        }) {
            Ok(pane) => {
                self.pane = pane;
                self.launched_window = self.context_window;
                self.record = next;
                Ok(())
            }
            Err(err) => {
                if let Ok(pane) =
                    Self::launch_pane(&self.cli, &self.record, self.mode, self.launched_window)
                {
                    self.pane = pane;
                }
                Err(err)
            }
        }
    }

    async fn send(
        &mut self,
        text: String,
        policy_mode: Option<PolicyMode>,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<String> {
        let text = text.replace("\r\n", "\n");
        validate_text(&text, true)?;
        ensure!(!text.trim().is_empty(), "Claude Code prompt is empty");
        ensure!(
            !text.trim_start().starts_with(['/', '!']),
            "use Claude Code's native terminal for slash commands and shell mode",
        );
        ensure!(
            policy_mode.is_none_or(|mode| mode == self.mode),
            "choose Claude Code permissions when opening the thread",
        );
        ensure!(
            self.turn.is_none(),
            "Claude Code already has an active Roder turn"
        );
        ensure!(
            !self.observe().await?.closed,
            "Claude Code exited. Unload and resume the thread to reopen it."
        );
        self.select_model(model, reasoning).await?;
        let id = Uuid::new_v4().to_string();
        let turn = ActiveTurn::new(id.clone(), text);
        self.store.save_turn(self.record.id, &turn.history)?;
        if self.record.preview.is_empty() {
            self.record.preview = preview(turn.pending_prompt.as_deref().unwrap_or_default());
            self.store.save(&self.record)?;
        }
        self.turn = Some(turn);
        self.events.push_back(BackendEvent::TurnStarted {
            turn_id: id.clone(),
        });
        Ok(id)
    }

    async fn interrupt(&mut self) -> anyhow::Result<()> {
        self.pane.key("Escape").await?;
        self.finish("interrupted");
        Ok(())
    }

    async fn steer(&mut self, text: String) -> anyhow::Result<String> {
        let text = text.replace("\r\n", "\n");
        validate_text(&text, true)?;
        ensure!(
            !text.trim().is_empty() && !text.trim_start().starts_with(['/', '!']),
            "Claude Code steering requires a plain text correction"
        );
        let frame = self.observe().await?;
        let composer = Composer::from_frame(&frame);
        let turn = self
            .turn
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("no active Claude Code turn to steer"))?;
        ensure!(
            !frame.closed
                && composer.busy
                && composer.empty
                && turn.pending_prompt.is_none()
                && self.requests.is_empty(),
            "Claude Code is not accepting steering input right now"
        );
        self.pane.submit(&text).await?;
        let id = turn.history.id.clone();
        turn.history.items.push(BackendHistoryItem::User {
            id: format!("{id}-steer-{}", turn.history.items.len()),
            text: text.clone(),
            images: Vec::new(),
        });
        // The PTY has accepted the input. Never report a later cache write
        // failure as a failed send, which could cause the caller to resend it.
        self.events
            .push_back(BackendEvent::QueuedInputDelivered(UserMessage::text(text)));
        Ok(id)
    }

    async fn archive(&mut self) -> anyhow::Result<()> {
        self.shutdown().await?;
        self.record.archived = true;
        self.record.updated_at = now();
        self.store.save(&self.record)
    }

    async fn approve(&mut self, request_id: &str, approved: bool) -> anyhow::Result<()> {
        self.approve_request(request_id, approved).await
    }

    async fn answer(
        &mut self,
        request_id: &str,
        answers: Vec<(String, String)>,
    ) -> anyhow::Result<()> {
        self.answer_question(request_id, answers)
    }

    async fn next_event(&mut self) -> anyhow::Result<BackendEvent> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(event);
            }
            if self.turn.is_none() {
                return std::future::pending().await;
            }
            self.poll.tick().await;
            self.observe().await?;
        }
    }

    async fn terminal_frame(&mut self) -> anyhow::Result<BackendTerminalFrame> {
        self.observe().await
    }

    async fn terminal_input(&mut self, input: BackendTerminalInput) -> anyhow::Result<()> {
        let frame = self.observe().await?;
        ensure!(
            !frame.closed,
            "Claude Code exited. Unload and resume the thread to reopen it."
        );
        if let BackendTerminalInput::Command { command, arguments } = input {
            ensure!(
                frame.ready_for_turn,
                "Claude's composer is unavailable for a menu command"
            );
            validate_text(&arguments, false)?;
            let mut text = command.slash_command().to_owned();
            if !arguments.trim().is_empty() {
                text.push(' ');
                text.push_str(arguments.trim());
            }
            self.pane.input(BackendTerminalInput::Text { text }).await?;
            return self.pane.key("Enter").await;
        }
        let interrupt =
            matches!(&input, BackendTerminalInput::Key { key } if key == "Escape" || key == "C-c");
        self.pane.input(input).await?;
        if interrupt && Composer::from_frame(&frame).busy {
            self.finish("interrupted");
        }
        Ok(())
    }

    async fn terminal_resize(&mut self, columns: u16, rows: u16) -> anyhow::Result<()> {
        self.pane.resize(columns, rows)
    }

    async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.finish("interrupted");
        let saved = self.refresh_record();
        self.pane.stop().await.and(saved)
    }
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn preview(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}
