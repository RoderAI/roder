use std::collections::VecDeque;

use anyhow::{Context, bail, ensure};
use async_trait::async_trait;
use roder_api::backend::{
    AgentBackendSession, BackendAutomation, BackendAutomationUpdate, BackendBranchPoint,
    BackendCommand, BackendCompaction, BackendEvent, BackendQueueCounts, BackendQueueModes,
    BackendQueueModesUpdate, BackendQueuedText, BackendSessionEntries, BackendSessionStats,
    BackendStart, BackendThreadSnapshot, QueuedInputDisposition,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::UserMessage;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{dialog::Dialog, events::Turn, model_id, rpc::Rpc};

mod commands;
use commands::{message_request, set_model, thinking_level, unix_time};

pub(crate) struct Session {
    rpc: Rpc,
    thread_id: String,
    model: String,
    reasoning: String,
    mode: PolicyMode,
    active: Option<Turn>,
    events: VecDeque<BackendEvent>,
    snapshot: BackendThreadSnapshot,
    prompt: Option<String>,
    agent_started: bool,
    dialogs: VecDeque<Dialog>,
    commands: Vec<BackendCommand>,
    commands_dirty: bool,
    confirmed_auto_retry: Option<bool>,
    pending_queue: BackendQueueCounts,
}

impl Session {
    pub(crate) async fn connect(
        mut rpc: Rpc,
        start: BackendStart,
        saved: Option<BackendThreadSnapshot>,
    ) -> anyhow::Result<Self> {
        let mut state = rpc.request(json!({"type": "get_state"})).await?;
        if let Some(model) = start.model.as_deref() {
            let current_provider = state["model"]["provider"].as_str();
            set_model(&mut rpc, model, current_provider).await?;
            state = rpc.request(json!({"type": "get_state"})).await?;
        }
        Self::from_state(rpc, start, saved, &state)
    }

    pub(crate) fn from_state(
        rpc: Rpc,
        start: BackendStart,
        saved: Option<BackendThreadSnapshot>,
        state: &Value,
    ) -> anyhow::Result<Self> {
        let model = model_id(&state["model"]).unwrap_or_default();
        ensure!(
            !model.is_empty() && model != "unknown/unknown",
            "Pi has no active model; open `pi` and use /login or configure a provider"
        );
        let thread_id = state["sessionId"]
            .as_str()
            .context("Pi did not report a session ID")?
            .to_owned();
        ensure!(
            start
                .resume_thread
                .as_ref()
                .is_none_or(|id| id == &thread_id),
            "Pi did not reopen the requested session"
        );
        let reasoning = thinking_level(state).to_owned();
        let now = unix_time();
        Ok(Self {
            rpc,
            thread_id,
            model,
            reasoning,
            mode: start.policy_mode,
            active: None,
            events: VecDeque::new(),
            prompt: None,
            agent_started: false,
            dialogs: VecDeque::new(),
            commands: Vec::new(),
            commands_dirty: true,
            confirmed_auto_retry: None,
            pending_queue: BackendQueueCounts::default(),
            snapshot: saved.unwrap_or_else(|| BackendThreadSnapshot {
                name: crate::storage::session_name(&state["sessionName"]),
                cwd: start.cwd.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                ..Default::default()
            }),
        })
    }

    async fn configure(
        &mut self,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<()> {
        if let Some(model) = model.as_deref() {
            let current_provider = self.model.split_once('/').map(|(provider, _)| provider);
            let (provider, id) = crate::parse_model_spec(model, current_provider)?;
            let canonical = format!("{provider}/{id}");
            if canonical != self.model {
                set_model(&mut self.rpc, &canonical, Some(&provider)).await?;
                self.model = canonical;
            }
        }
        if let Some(level) = reasoning.as_deref().filter(|level| !level.is_empty()) {
            self.rpc
                .request(json!({"type": "set_thinking_level", "level": level}))
                .await?;
        }
        if model.is_some() || reasoning.is_some() {
            self.refresh_model_selection().await?;
        }
        Ok(())
    }

    async fn next_record(&mut self) -> anyhow::Result<()> {
        let record = self.rpc.next_record().await?;
        if record["type"] == "response" {
            if self.prompt.as_deref() == record["id"].as_str() && self.prompt.take().is_some() {
                match crate::rpc::response_data(&record, "prompt") {
                    Ok(data) if data["disposition"] == "handled" && !self.agent_started => {
                        self.finish_prompt("completed".into());
                    }
                    Ok(_) => {}
                    Err(error) => self.finish_prompt(error.to_string()),
                }
            }
            return Ok(());
        }
        if record["type"] == "extension_ui_request" {
            if let Some(action) = crate::dialog::ui_action(&record) {
                self.events.push_back(BackendEvent::Ui(action));
            } else if crate::rpc::requires_dialog_response(&record) {
                self.expire_dialog();
                let dialog = Dialog::parse(&record)?;
                if self.dialogs.is_empty() {
                    self.dialogs.push_back(dialog);
                    self.show_next_dialog();
                } else {
                    self.dialogs.push_back(dialog);
                }
            }
            return Ok(());
        }
        if record["type"] == "session_info_changed" {
            let name = crate::storage::session_name(&record["name"]);
            if name != self.snapshot.name {
                self.snapshot.name = name.clone();
                self.snapshot.updated_at = unix_time();
                self.events.push_back(BackendEvent::ThreadNameChanged(name));
            }
            return Ok(());
        }
        if record["type"] == "agent_start" {
            self.agent_started = true;
        }
        if self.active.is_some() {
            match record["type"].as_str() {
                Some("queue_update") => {
                    if let (Some(steering), Some(follow_up)) =
                        (record["steering"].as_array(), record["followUp"].as_array())
                    {
                        self.record_queue_counts(BackendQueueCounts {
                            steering: steering.len(),
                            follow_up: follow_up.len(),
                        });
                    }
                    return Ok(());
                }
                Some("agent_settled") => self.record_queue_counts(BackendQueueCounts::default()),
                _ => {}
            }
        }
        if let Some(turn) = &mut self.active
            && turn.ingest(&record, &mut self.events)
        {
            self.active = None;
            self.dialogs.clear();
            self.snapshot.updated_at = unix_time();
        }
        Ok(())
    }

    fn finish_prompt(&mut self, status: String) {
        if let Some(turn) = self.active.take() {
            self.record_queue_counts(BackendQueueCounts::default());
            self.dialogs.clear();
            self.snapshot.updated_at = unix_time();
            self.events.push_back(BackendEvent::TurnFinished {
                turn_id: turn.id,
                status,
            });
        }
    }

    fn record_queue_counts(&mut self, pending: BackendQueueCounts) {
        if self.pending_queue != pending {
            self.pending_queue = pending;
            self.events.push_back(BackendEvent::QueueChanged(pending));
        }
    }

    fn show_next_dialog(&mut self) {
        let now = Instant::now();
        while self
            .dialogs
            .front()
            .and_then(|dialog| dialog.deadline)
            .is_some_and(|deadline| deadline <= now)
        {
            self.dialogs.pop_front();
        }
        if let Some(dialog) = self.dialogs.front() {
            self.events.push_back(dialog.event());
        }
    }

    fn expire_dialog(&mut self) {
        if self
            .dialogs
            .front()
            .and_then(|dialog| dialog.deadline)
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            let request_id = self.dialogs.pop_front().expect("checked front").id;
            self.events
                .push_back(BackendEvent::QuestionExpired { request_id });
            self.show_next_dialog();
        }
    }
}

#[async_trait]
impl AgentBackendSession for Session {
    fn thread_id(&self) -> &str {
        &self.thread_id
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn reasoning(&self) -> &str {
        &self.reasoning
    }

    fn snapshot(&self) -> BackendThreadSnapshot {
        BackendThreadSnapshot {
            reasoning: Some(self.reasoning.clone()),
            ..self.snapshot.clone()
        }
    }

    async fn refresh_model_selection(&mut self) -> anyhow::Result<()> {
        let state = self.rpc.request(json!({"type": "get_state"})).await?;
        ensure!(
            state["sessionId"] == self.thread_id,
            "Pi reported model settings for a different session"
        );
        self.model = model_id(&state["model"])?;
        self.reasoning = thinking_level(&state).into();
        Ok(())
    }

    async fn select_model(
        &mut self,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<()> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before changing model settings"
        );
        self.configure(model, reasoning).await
    }

    async fn send(
        &mut self,
        text: String,
        mode: Option<PolicyMode>,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<String> {
        self.send_message(UserMessage::text(text), mode, model, reasoning)
            .await
    }

    async fn send_message(
        &mut self,
        message: UserMessage,
        mode: Option<PolicyMode>,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<String> {
        self.send_turn_message(message, mode, model, reasoning)
            .await
    }

    async fn steer(&mut self, text: String) -> anyhow::Result<String> {
        self.steer_message(UserMessage::text(text)).await
    }

    async fn steer_message(&mut self, message: UserMessage) -> anyhow::Result<String> {
        let active = self.active.as_ref().context("no active turn to steer")?;
        self.rpc
            .request(message_request("steer", &message)?)
            .await?;
        Ok(active.id.clone())
    }

    async fn follow_up_message(
        &mut self,
        message: UserMessage,
    ) -> anyhow::Result<QueuedInputDisposition> {
        self.follow_up_turn_message(message).await
    }

    async fn interrupt(&mut self) -> anyhow::Result<()> {
        self.interrupt_with_queue().await.map(|_| ())
    }

    async fn interrupt_with_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        self.interrupt_turn_with_queue().await
    }

    async fn clear_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        let result = self.rpc.request(json!({"type": "clear_queue"})).await?;
        serde_json::from_value(result).context("Pi did not return valid cleared queue text")
    }

    async fn abort_retry(&mut self) -> anyhow::Result<()> {
        self.abort_turn_retry().await
    }

    async fn compact(
        &mut self,
        preserve_hint: Option<String>,
        policy_mode: PolicyMode,
    ) -> anyhow::Result<BackendCompaction> {
        self.compact_session(preserve_hint, policy_mode).await
    }

    async fn branch_points(&mut self) -> anyhow::Result<Vec<BackendBranchPoint>> {
        self.list_branch_points().await
    }

    async fn list_commands(&mut self) -> anyhow::Result<Vec<BackendCommand>> {
        self.fetch_commands().await
    }

    async fn session_entries(
        &mut self,
        cursor: Option<&str>,
        limit: usize,
    ) -> anyhow::Result<BackendSessionEntries> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before reading session entries"
        );
        crate::session_entries::read(&mut self.rpc, cursor, limit).await
    }

    async fn rename(&mut self, name: &str) -> anyhow::Result<String> {
        self.rename_session(name).await
    }

    async fn session_stats(&mut self) -> anyhow::Result<BackendSessionStats> {
        self.fetch_session_stats().await
    }

    async fn automation(
        &mut self,
        update: Option<BackendAutomationUpdate>,
    ) -> anyhow::Result<BackendAutomation> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before accessing automation settings"
        );
        crate::automation::settings(
            &mut self.rpc,
            &self.thread_id,
            &mut self.confirmed_auto_retry,
            update,
        )
        .await
    }

    async fn queue_modes(&mut self) -> anyhow::Result<BackendQueueModes> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before reading queue modes"
        );
        crate::queue::modes(&mut self.rpc, &self.thread_id).await
    }

    async fn set_queue_modes(
        &mut self,
        update: BackendQueueModesUpdate,
    ) -> anyhow::Result<BackendQueueModes> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before changing queue modes"
        );
        crate::queue::set_modes(&mut self.rpc, &self.thread_id, update).await
    }

    async fn export_html(&mut self) -> anyhow::Result<String> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before exporting"
        );
        crate::export::html(&mut self.rpc).await
    }

    async fn archive(&mut self) -> anyhow::Result<()> {
        self.shutdown().await
    }

    async fn approve(&mut self, _request_id: &str, _approved: bool) -> anyhow::Result<()> {
        bail!("Pi does not expose tool approval requests")
    }

    async fn answer(
        &mut self,
        request_id: &str,
        answers: Vec<(String, String)>,
    ) -> anyhow::Result<()> {
        self.expire_dialog();
        let dialog = self
            .dialogs
            .front()
            .filter(|dialog| dialog.id == request_id)
            .context("no matching open Pi extension dialog")?;
        self.rpc.dialog_response(dialog.response(&answers)?).await?;
        self.dialogs.pop_front();
        self.show_next_dialog();
        Ok(())
    }

    async fn next_event(&mut self) -> anyhow::Result<BackendEvent> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(event);
            }
            self.expire_dialog();
            if !self.events.is_empty() {
                continue;
            }
            if let Some(deadline) = self.dialogs.front().and_then(|dialog| dialog.deadline) {
                tokio::select! {
                    result = self.next_record() => result?,
                    () = tokio::time::sleep_until(deadline) => {}
                }
            } else {
                self.next_record().await?;
            }
        }
    }

    async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.rpc.shutdown().await
    }
}
