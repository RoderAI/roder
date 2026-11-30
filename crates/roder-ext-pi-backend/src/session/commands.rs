use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use roder_api::backend::{
    AgentBackendSession, BackendBranchPoint, BackendCommand, BackendCompaction, BackendEvent,
    BackendQueuedText, BackendSessionStats, QueuedInputDisposition,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::UserMessage;
use serde_json::{Value, json};

use crate::{events::Turn, rpc::Rpc};

use super::Session;

impl Session {
    pub(super) async fn send_turn_message(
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

    pub(super) async fn follow_up_turn_message(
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

    pub(super) async fn interrupt_turn_with_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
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

    pub(super) async fn abort_turn_retry(&mut self) -> anyhow::Result<()> {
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

    pub(super) async fn compact_session(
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

    pub(super) async fn list_branch_points(&mut self) -> anyhow::Result<Vec<BackendBranchPoint>> {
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

    pub(super) async fn fetch_commands(&mut self) -> anyhow::Result<Vec<BackendCommand>> {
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

    pub(super) async fn rename_session(&mut self, name: &str) -> anyhow::Result<String> {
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

    pub(super) async fn fetch_session_stats(&mut self) -> anyhow::Result<BackendSessionStats> {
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
}

pub(super) fn message_request(command: &str, message: &UserMessage) -> anyhow::Result<Value> {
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

pub(super) async fn set_model(
    rpc: &mut Rpc,
    model: &str,
    fallback_provider: Option<&str>,
) -> anyhow::Result<()> {
    let (provider, id) = crate::parse_model_spec(model, fallback_provider)?;
    rpc.request(json!({"type": "set_model", "provider": provider, "modelId": id}))
        .await?;
    Ok(())
}

pub(super) fn thinking_level(state: &Value) -> &str {
    state["thinkingLevel"].as_str().unwrap_or("off")
}

pub(super) fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
