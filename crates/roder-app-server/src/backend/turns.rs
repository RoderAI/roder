use roder_api::BACKEND_PI;
use roder_protocol::{
    TurnInterruptParams, TurnInterruptResult, TurnStartParams, TurnStartResult, TurnSteerParams,
};
use serde_json::{Value, json};

use super::model_ref::{parse_backend_selection, wire_model};
use super::session::backend_message;
use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn turn_start(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnStartParams = serde_json::from_value(params)?;
        if self.backend.has_terminal() {
            anyhow::ensure!(
                params.input.iter().all(|item| item.kind == "text"
                    && item.path.is_none()
                    && item.image_url.is_none())
                    && params.developer_context.is_none()
                    && params.mcp_auth_token.is_none()
                    && params.service_tier.is_none()
                    && !params.task_ledger_required,
                "Claude Code turn/start accepts text prompts; use the terminal for native attachments and configuration"
            );
        }
        let message = backend_message(params.prompt, params.input)?;
        let selected = if self.backend.has_terminal() || self.backend.id() == BACKEND_PI {
            None
        } else {
            self.selected_model.read().await.clone()
        };
        let (requested_provider, requested_model) =
            parse_backend_selection(self.backend.id(), None, params.model_provider, params.model)?;
        let model = match (requested_provider, requested_model) {
            (Some(provider), Some(model)) => Some(wire_model(self.backend.id(), &provider, &model)),
            (None, Some(model)) => Some(model),
            _ => selected
                .as_ref()
                .map(|entry| wire_model(self.backend.id(), &entry.provider, &entry.model)),
        };
        let reasoning = params
            .reasoning
            .or_else(|| selected.map(|entry| entry.reasoning));
        // A branch reads the source from disk. Serialize prompt submission so
        // it cannot race the branch's idle-state check.
        let _lifecycle = self.terminal_lifecycle.lock().await;
        let policy_mode = params
            .policy_mode
            .or(self.thread_mode(&params.thread_id).await);
        let turn_id = self
            .command(&params.thread_id, |tx| {
                Command::Send(message, policy_mode, model, reasoning, tx)
            })
            .await?;
        Ok(serde_json::to_value(TurnStartResult { turn_id })?)
    }

    pub(super) async fn turn_steer(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnSteerParams = serde_json::from_value(params)?;
        let message = backend_message(params.prompt, params.input)?;
        let turn_id = self
            .command(&params.thread_id, |tx| {
                Command::Steer(params.expected_turn_id, message, tx)
            })
            .await?;
        Ok(json!({"turnId":turn_id}))
    }

    pub(super) async fn turn_interrupt(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnInterruptParams = serde_json::from_value(params)?;
        let cleared = self
            .command(&params.thread_id, |reply| {
                Command::Interrupt(params.turn_id.clone(), reply)
            })
            .await?;
        Ok(serde_json::to_value(TurnInterruptResult {
            turn_id: params.turn_id,
            cleared_queue: (!cleared.is_empty()).then_some(cleared),
        })?)
    }

    pub(super) async fn approve(&self, params: Value) -> anyhow::Result<Value> {
        let id = params["approvalId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing approvalId"))?;
        let thread_id = self
            .request_routes
            .read()
            .await
            .get(id)
            .map(|request| request.thread_id().to_owned())
            .ok_or_else(|| anyhow::anyhow!("approval request expired"))?;
        let approved = params["approved"].as_bool().unwrap_or(false);
        self.command(&thread_id, |tx| {
            Command::Approve(id.to_owned(), approved, tx)
        })
        .await?;
        Ok(json!({"resolved":true}))
    }

    pub(super) async fn answer(&self, params: Value) -> anyhow::Result<Value> {
        let id = params["requestId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing requestId"))?;
        let thread_id = self
            .request_routes
            .read()
            .await
            .get(id)
            .map(|request| request.thread_id().to_owned())
            .ok_or_else(|| anyhow::anyhow!("question request expired"))?;
        let answers = params["answers"]
            .as_object()
            .map(|answers| {
                answers
                    .iter()
                    .filter_map(|(key, value)| {
                        value
                            .as_str()
                            .map(|answer| (key.clone(), answer.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.command(&thread_id, |tx| Command::Answer(id.to_owned(), answers, tx))
            .await?;
        Ok(json!({"resolved":true}))
    }
}
