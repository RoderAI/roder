use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::ensure;
use roder_api::backend::{
    AgentBackendSession, BackendEvent, BackendHistoryTurn, BackendQuestion, BackendTerminalFrame,
    BackendTerminalInput, BackendThreadSnapshot,
};
use roder_api::policy_mode::PolicyMode;
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::time::{Interval, MissedTickBehavior};
use uuid::Uuid;

use crate::hooks::{self, Event, Observation};
use crate::pane::{Pane, validate_text};
use crate::store::{NativeSession, Record, Store, read_json};

mod screen;
mod turn;
use screen::{Composer, trust, trust_selection};
use turn::ActiveTurn;

enum Request {
    Trust,
    Permission(PathBuf),
    Question {
        reply: PathBuf,
        input: Value,
        questions: Vec<BackendQuestion>,
    },
}

pub(crate) struct Session {
    pane: Pane,
    store: Arc<Store>,
    record: Record,
    _lock: File,
    id: String,
    mode: PolicyMode,
    history: Vec<BackendHistoryTurn>,
    turn: Option<ActiveTurn>,
    events: VecDeque<BackendEvent>,
    requests: HashMap<String, Request>,
    poll: Interval,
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
        let pane = Pane::start(
            cli,
            &record.cwd,
            &record.model,
            permission_mode(mode),
            (flag, &session_id),
            &hooks::settings(),
        )?;
        record.updated_at = now();
        store.save(&record)?;
        let mut poll = tokio::time::interval(Duration::from_millis(110));
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Ok(Self {
            pane,
            store,
            id: record.id.to_string(),
            record,
            _lock: lock,
            mode,
            history,
            turn: None,
            events: VecDeque::new(),
            requests: HashMap::new(),
            poll,
        })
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
            for request in self.requests.drain().map(|(_, request)| request) {
                match request {
                    Request::Trust => {}
                    Request::Permission(reply) => {
                        let _ = hooks::reply(&reply, permission(false));
                    }
                    Request::Question { reply, .. } => {
                        let _ = hooks::reply(
                            &reply,
                            json!({"hookSpecificOutput":{
                                "hookEventName":"PreToolUse","permissionDecision":"deny",
                                "permissionDecisionReason":"The Roder turn ended",
                            }}),
                        );
                    }
                }
            }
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

    fn observe_hooks(&mut self) -> anyhow::Result<()> {
        for Observation { event, request } in hooks::drain(self.pane.state_dir())? {
            let Some(turn) = self
                .turn
                .as_mut()
                .filter(|turn| turn.pending_prompt.is_none())
            else {
                if let Some(reply) = request {
                    hooks::reply(&reply, json!({}))?;
                }
                continue;
            };
            if let Some(reply) = request {
                let id = Uuid::new_v4().to_string();
                match event {
                    Event::PermissionRequest {
                        tool_name,
                        tool_input,
                    } => {
                        let description = format!(
                            "Allow Claude Code to use {tool_name}?\n\n{}",
                            turn::tool_text(&tool_input)
                        );
                        self.requests.insert(id.clone(), Request::Permission(reply));
                        self.events.push_back(BackendEvent::Approval {
                            request_id: id,
                            description,
                        });
                    }
                    Event::PreToolUse {
                        tool_name,
                        tool_use_id,
                        tool_input,
                    } if tool_name == "AskUserQuestion" => {
                        turn.start_tool(
                            &mut self.events,
                            tool_use_id,
                            tool_name,
                            tool_input.clone(),
                        );
                        if let Some(questions) = hooks::questions(&tool_input) {
                            self.requests.insert(
                                id.clone(),
                                Request::Question {
                                    reply,
                                    input: tool_input,
                                    questions: questions.clone(),
                                },
                            );
                            self.events.push_back(BackendEvent::Question {
                                request_id: id,
                                questions,
                            });
                        } else {
                            hooks::reply(&reply, json!({}))?;
                            self.events.push_back(BackendEvent::Notice("Claude Code opened a question that needs its native terminal controls.".into()));
                        }
                    }
                    _ => hooks::reply(&reply, json!({}))?,
                }
            } else {
                turn.observe(event, &mut self.events);
            }
        }
        Ok(())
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
        "medium"
    }

    fn snapshot(&self) -> BackendThreadSnapshot {
        BackendThreadSnapshot {
            turns: self.history.clone(),
            ..self.record.snapshot()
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
            model.as_deref().is_none_or(|model| model == self.model())
                && reasoning
                    .as_deref()
                    .is_none_or(|reasoning| reasoning == self.reasoning())
                && policy_mode.is_none_or(|mode| mode == self.mode),
            "choose the Claude model and permissions when opening the thread",
        );
        ensure!(
            self.turn.is_none(),
            "Claude Code already has an active Roder turn"
        );
        ensure!(
            !self.observe().await?.closed,
            "Claude Code exited. Unload and resume the thread to reopen it."
        );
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

    async fn archive(&mut self) -> anyhow::Result<()> {
        self.shutdown().await?;
        self.record.archived = true;
        self.record.updated_at = now();
        self.store.save(&self.record)
    }

    async fn approve(&mut self, request_id: &str, approved: bool) -> anyhow::Result<()> {
        match self.requests.get(request_id) {
            Some(Request::Trust) => trust(&mut self.pane, approved).await?,
            Some(Request::Permission(reply)) => hooks::reply(reply, permission(approved))?,
            _ => anyhow::bail!("Claude Code approval expired"),
        }
        let request = self.requests.remove(request_id);
        if !approved && matches!(request, Some(Request::Trust)) {
            self.finish("interrupted");
        }
        Ok(())
    }

    async fn answer(
        &mut self,
        request_id: &str,
        answers: Vec<(String, String)>,
    ) -> anyhow::Result<()> {
        let Some(Request::Question {
            reply,
            input,
            questions,
        }) = self.requests.get(request_id)
        else {
            anyhow::bail!("Claude Code question expired");
        };
        ensure!(
            answers.len() == questions.len(),
            "answer every Claude Code question"
        );
        let mut result = serde_json::Map::new();
        for (key, answer) in answers {
            let question = questions
                .iter()
                .find(|q| q.id == key)
                .ok_or_else(|| anyhow::anyhow!("unknown Claude Code question {key}"))?;
            ensure!(
                !answer.trim().is_empty() && answer.len() <= 4096,
                "invalid Claude Code answer"
            );
            result.insert(question.text.clone(), json!(answer));
        }
        ensure!(
            result.len() == questions.len(),
            "answer each Claude Code question exactly once"
        );
        let mut input = input.clone();
        input["answers"] = Value::Object(result);
        hooks::reply(
            reply,
            json!({"hookSpecificOutput":{
                "hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":input
            }}),
        )?;
        self.requests.remove(request_id);
        Ok(())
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

fn permission(approved: bool) -> Value {
    let decision = if approved {
        json!({"behavior":"allow"})
    } else {
        json!({"behavior":"deny","message":"The user denied permission in Roder"})
    };
    json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":decision}})
}

fn permission_mode(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "acceptEdits",
        PolicyMode::Plan => "plan",
        PolicyMode::Bypass => "bypassPermissions",
    }
}
