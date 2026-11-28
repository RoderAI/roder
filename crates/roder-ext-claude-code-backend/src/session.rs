use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::ensure;
use roder_api::backend::{
    AgentBackendSession, BackendEvent, BackendTerminalFrame, BackendTerminalInput,
    BackendThreadSnapshot,
};
use roder_api::policy_mode::PolicyMode;
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;
use tokio::time::{Instant, Interval, MissedTickBehavior};
use uuid::Uuid;

use crate::pane::{Pane, validate_text};
use crate::store::{NativeSession, Record, Store, read_json};

struct ActiveTurn {
    id: String,
    submitted: Instant,
    saw_busy: bool,
}

pub(crate) struct Session {
    pane: Pane,
    store: Arc<Store>,
    record: Record,
    _lock: File,
    id: String,
    mode: PolicyMode,
    turn: Option<ActiveTurn>,
    events: VecDeque<BackendEvent>,
    poll: Interval,
}

#[derive(Deserialize)]
struct Prompt {
    prompt: String,
}

#[derive(Deserialize)]
struct Stop {
    hook_event_name: String,
    last_assistant_message: Option<String>,
}

impl Session {
    pub async fn start(
        store: Arc<Store>,
        mut record: Record,
        lock: File,
        cli: &Path,
        mode: PolicyMode,
    ) -> anyhow::Result<Self> {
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
            &settings(),
        )
        .await?;
        record.updated_at = now();
        store.save(&record)?;
        let mut poll = tokio::time::interval(Duration::from_millis(175));
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Ok(Self {
            pane,
            store,
            id: record.id.to_string(),
            record,
            _lock: lock,
            mode,
            turn: None,
            events: VecDeque::new(),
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

    fn finish(&mut self, status: &str, output: Option<String>) {
        if let Some(turn) = self.turn.take() {
            if let Some(text) = output.filter(|text| !text.is_empty()) {
                self.events.push_back(BackendEvent::Text(text));
            }
            self.events.push_back(BackendEvent::TurnFinished {
                turn_id: turn.id,
                status: status.into(),
            });
        }
    }

    async fn observe(&mut self) -> anyhow::Result<BackendTerminalFrame> {
        let mut frame = self.pane.frame().await?;
        self.refresh_record()?;
        let screen = Composer::from_frame(&frame);
        if let Some(turn) = self.turn.as_mut() {
            turn.saw_busy |= screen.busy;
            if frame.closed {
                self.finish("Claude Code exited during the turn", None);
            } else if screen.ready {
                let stop = read_json::<Stop>(&self.pane.state_dir().join("stop.json")).ok();
                if let Some(stop) = stop {
                    let status = if stop.hook_event_name == "StopFailure" {
                        "Claude Code reported an API failure"
                    } else {
                        "completed"
                    };
                    self.finish(status, stop.last_assistant_message);
                } else if turn.saw_busy {
                    self.finish("completed", None);
                } else if turn.submitted.elapsed() > Duration::from_secs(15) {
                    self.finish("Claude Code did not confirm the submitted prompt", None);
                }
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
        self.record.snapshot()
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
            !text.trim_start().starts_with(['/', '!', '@']),
            "use terminal input for Claude Code commands, shell mode, and native pickers"
        );
        ensure!(
            model.as_deref().is_none_or(|model| model == self.model())
                && reasoning
                    .as_deref()
                    .is_none_or(|reasoning| reasoning == self.reasoning())
                && policy_mode.is_none_or(|mode| mode == self.mode),
            "set the model and permissions when opening the thread or use Claude Code's native controls"
        );
        ensure!(
            self.turn.is_none(),
            "Claude Code already has an active Roder turn"
        );
        let frame = self.observe().await?;
        let screen = Composer::from_frame(&frame);
        ensure!(
            screen.ready && screen.empty,
            "Claude Code's empty composer is unavailable; check the terminal for a dialog, active turn, or existing draft"
        );
        let stop = self.pane.state_dir().join("stop.json");
        match std::fs::remove_file(stop) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        self.pane.submit(&text).await?;
        let id = Uuid::new_v4().to_string();
        self.turn = Some(ActiveTurn {
            id: id.clone(),
            submitted: Instant::now(),
            saw_busy: false,
        });
        self.events.push_back(BackendEvent::TurnStarted {
            turn_id: id.clone(),
        });
        Ok(id)
    }

    async fn interrupt(&mut self) -> anyhow::Result<()> {
        self.pane.key("Escape").await?;
        self.finish("interrupted", None);
        Ok(())
    }

    async fn archive(&mut self) -> anyhow::Result<()> {
        self.shutdown().await?;
        self.record.archived = true;
        self.record.updated_at = now();
        self.store.save(&self.record)
    }

    async fn approve(&mut self, _: &str, _: bool) -> anyhow::Result<()> {
        anyhow::bail!("use terminal input to answer Claude Code permission prompts")
    }

    async fn answer(&mut self, _: &str, _: Vec<(String, String)>) -> anyhow::Result<()> {
        anyhow::bail!("use terminal input to answer Claude Code questions")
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
            "Claude Code has exited; close and resume the thread to start a new pane"
        );
        let interrupt_key =
            matches!(&input, BackendTerminalInput::Key { key } if key == "Escape" || key == "C-c");
        self.pane.input(input).await?;
        if interrupt_key && Composer::from_frame(&frame).busy {
            self.finish("interrupted", None);
        }
        Ok(())
    }

    async fn terminal_resize(&mut self, columns: u16, rows: u16) -> anyhow::Result<()> {
        self.pane.resize(columns, rows).await
    }

    async fn shutdown(&mut self) -> anyhow::Result<()> {
        let saved = self.refresh_record();
        let stopped = self.pane.stop().await;
        stopped.and(saved)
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

fn permission_mode(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "acceptEdits",
        PolicyMode::Plan => "plan",
        PolicyMode::Bypass => "bypassPermissions",
    }
}

fn settings() -> String {
    fn hook(file: &str) -> serde_json::Value {
        let command = format!(
            "state=\"$RODER_CLAUDE_TERMINAL_STATE\"; test -d \"$state\" && cat > \"$state/{file}.$$\" && mv -f \"$state/{file}.$$\" \"$state/{file}\"",
        );
        json!([{"hooks":[{"type":"command","command":command,"timeout":5}]}])
    }
    json!({"hooks":{
        "SessionStart": hook("session.json"),
        "UserPromptSubmit": hook("prompt.json"),
        "Stop": hook("stop.json"),
        "StopFailure": hook("stop.json"),
    }})
    .to_string()
}

struct Composer {
    ready: bool,
    empty: bool,
    busy: bool,
}

impl Composer {
    fn from_frame(frame: &BackendTerminalFrame) -> Self {
        let border = |line: &str| line.starts_with("────");
        let composer = frame
            .lines
            .windows(3)
            .rposition(|lines| border(&lines[0]) && lines[1].starts_with('❯') && border(&lines[2]));
        let busy = composer.is_some_and(|row| {
            frame
                .lines
                .iter()
                .skip(row + 3)
                .take(4)
                .any(|line| line.contains("esc to interrupt"))
        });
        let empty = composer.is_some_and(|row| frame.lines[row + 1].trim() == "❯");
        Self {
            ready: !frame.closed && composer.is_some() && !busy,
            empty,
            busy,
        }
    }
}
