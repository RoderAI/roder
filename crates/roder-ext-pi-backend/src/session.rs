use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail, ensure};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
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
            set_model(&mut rpc, model).await?;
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
        if let Some(model) = model.as_deref().filter(|model| *model != self.model) {
            set_model(&mut self.rpc, model).await?;
            self.model = model.into();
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
        let mode = mode.unwrap_or(self.mode);
        ensure!(
            mode == PolicyMode::Bypass,
            "Pi tools run with your account's permissions and do not support Roder approval modes; select Bypass mode or use --yolo to run a Pi turn"
        );
        ensure!(
            self.active.is_none(),
            "a Pi turn is already active; steer or interrupt it"
        );
        let request = message_request("prompt", &message)?;
        self.configure(model, reasoning).await?;
        self.prompt = Some(self.rpc.submit(request).await?);
        self.agent_started = false;
        self.commands_dirty = true;
        let id = uuid::Uuid::new_v4().to_string();
        if self.snapshot.preview.is_empty() {
            self.snapshot.preview = message.text.chars().take(80).collect();
        }
        self.snapshot.updated_at = unix_time();
        self.events.push_back(BackendEvent::TurnStarted {
            turn_id: id.clone(),
        });
        self.active = Some(Turn::new(id.clone()));
        Ok(id)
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
        ensure!(self.active.is_some(), "no active Pi turn for a follow-up");
        ensure!(
            self.dialogs.is_empty(),
            "finish the Pi extension dialog before sending a follow-up"
        );
        let request = message_request("follow_up", &message)?;
        let state = self.rpc.request(json!({"type":"get_state"})).await?;
        ensure!(
            state["isStreaming"] == true,
            "Pi is not streaming an active turn for a follow-up"
        );
        let response = self.rpc.request(request).await?;
        match response["disposition"].as_str() {
            Some("queued") => Ok(QueuedInputDisposition::Queued),
            Some("handled") => Ok(QueuedInputDisposition::Handled),
            _ => bail!("Pi returned an unknown follow-up disposition"),
        }
    }

    async fn interrupt(&mut self) -> anyhow::Result<()> {
        self.interrupt_with_queue().await.map(|_| ())
    }

    async fn interrupt_with_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        if self.active.is_none() {
            return Ok(BackendQueuedText::default());
        }
        // Pi's abort alone can resume work from its steering/follow-up queue.
        let cleared = self.clear_queue().await;
        while let Some(dialog) = self.dialogs.pop_front() {
            self.rpc.dialog_response(dialog.response(&[])?).await?;
        }
        self.rpc.request(json!({"type": "abort"})).await?;
        cleared
    }

    async fn clear_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        let result = self.rpc.request(json!({"type": "clear_queue"})).await?;
        serde_json::from_value(result).context("Pi did not return valid cleared queue text")
    }

    async fn abort_retry(&mut self) -> anyhow::Result<()> {
        ensure!(
            self.active.as_ref().is_some_and(|turn| turn.provider_retry),
            "there is no active Pi provider retry"
        );
        self.rpc.request(json!({"type": "abort_retry"})).await?;
        if let Some(turn) = &mut self.active {
            turn.provider_retry = false;
        }
        Ok(())
    }

    async fn compact(
        &mut self,
        preserve_hint: Option<String>,
        policy_mode: PolicyMode,
    ) -> anyhow::Result<BackendCompaction> {
        if self.active.is_some() {
            return Ok(BackendCompaction {
                reason: Some("turn_active".into()),
                ..Default::default()
            });
        }
        ensure!(
            policy_mode == PolicyMode::Bypass,
            "select Bypass mode or use --yolo to compact a Pi session"
        );
        let mut request = json!({"type": "compact"});
        if let Some(hint) = preserve_hint {
            request["customInstructions"] = json!(hint);
        }
        let result = self
            .rpc
            .request_with_timeout(request, Duration::from_secs(300))
            .await?;
        ensure!(result.is_object(), "Pi did not return a compaction result");
        self.snapshot.updated_at = unix_time();
        Ok(crate::events::compacted(&result))
    }

    async fn branch_points(&mut self) -> anyhow::Result<Vec<BackendBranchPoint>> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before listing branch points"
        );
        let result = self
            .rpc
            .request(json!({"type":"get_fork_messages"}))
            .await?;
        let messages = result["messages"]
            .as_array()
            .context("Pi did not return branch points")?;
        let mut points = Vec::with_capacity(messages.len());
        for message in messages {
            let turn_id = message["entryId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .context("Pi did not report a branch point ID")?;
            let text = message["text"]
                .as_str()
                .context("Pi did not report branch point text")?;
            points.push(BackendBranchPoint {
                turn_id: turn_id.into(),
                text: text.into(),
            });
        }
        Ok(points)
    }

    async fn list_commands(&mut self) -> anyhow::Result<Vec<BackendCommand>> {
        if self.active.is_none() && self.commands_dirty {
            let data = self.rpc.request(json!({"type": "get_commands"})).await?;
            self.commands = data["commands"]
                .as_array()
                .context("Pi did not return a command list")?
                .iter()
                .filter_map(|command| {
                    let name = command["name"].as_str()?;
                    let source = match command["source"].as_str()? {
                        "extension" => "extension",
                        "prompt" => "prompt",
                        "skill" => "skill",
                        _ => return None,
                    };
                    if name.is_empty()
                        || name.starts_with('/')
                        || name.contains(char::is_whitespace)
                    {
                        return None;
                    }
                    Some(BackendCommand {
                        name: name.into(),
                        description: command["description"].as_str().map(str::to_owned),
                        source: source.into(),
                    })
                })
                .collect();
            self.commands_dirty = false;
        }
        Ok(self.commands.clone())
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
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before renaming"
        );
        let name = name.trim();
        ensure!(!name.is_empty(), "Pi session name cannot be empty");
        ensure!(
            !name.chars().any(char::is_control),
            "Pi session name cannot contain control characters"
        );
        if self.snapshot.name.as_deref() == Some(name) {
            return Ok(name.into());
        }
        self.rpc
            .request(json!({"type":"set_session_name","name":name}))
            .await?;
        let state = self.rpc.request(json!({"type":"get_state"})).await?;
        let name = crate::storage::session_name(&state["sessionName"])
            .context("Pi did not report the renamed session")?;
        self.snapshot.name = Some(name.clone());
        self.snapshot.updated_at = unix_time();
        Ok(name)
    }

    async fn session_stats(&mut self) -> anyhow::Result<BackendSessionStats> {
        ensure!(
            self.active.is_none(),
            "wait for the active Pi turn before reading session statistics"
        );
        let data = self
            .rpc
            .request(json!({"type":"get_session_stats"}))
            .await?;
        ensure!(
            data["sessionId"] == self.thread_id,
            "Pi statistics belong to a different session"
        );
        serde_json::from_value(data).context("invalid Pi session statistics")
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

fn message_request(command: &str, message: &UserMessage) -> anyhow::Result<Value> {
    let mut request = json!({"type": command, "message": message.text});
    if !message.images.is_empty() {
        let images = message
            .images
            .iter()
            .map(|image| {
                let (mime, data) = image
                    .image_url
                    .strip_prefix("data:")
                    .and_then(|url| url.split_once(";base64,"))
                    .context("Pi images must be inline base64 data URLs")?;
                ensure!(
                    mime.starts_with("image/")
                        && mime.len() > "image/".len()
                        && mime
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"/+.-".contains(&byte)),
                    "invalid Pi image MIME type"
                );
                ensure!(
                    !data.is_empty() && STANDARD.decode(data).is_ok(),
                    "invalid Pi image base64"
                );
                Ok(json!({"type": "image", "data": data, "mimeType": mime}))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        request["images"] = json!(images);
    }
    Ok(request)
}

async fn set_model(rpc: &mut Rpc, model: &str) -> anyhow::Result<()> {
    let (provider, id) = model
        .split_once('/')
        .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
        .context("Pi models must be specified as <provider>/<model-id>")?;
    rpc.request(json!({"type": "set_model", "provider": provider, "modelId": id}))
        .await?;
    Ok(())
}

fn thinking_level(state: &Value) -> &str {
    state["thinkingLevel"].as_str().unwrap_or("off")
}

fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
