use roder_protocol::{
    ModelSelectChoice, ThreadHistoryReadParams, ThreadHistoryReadResult, ThreadResumeParams,
    ThreadResumeResult, ThreadTerminalAck, ThreadTerminalInputParams, ThreadTerminalReadParams,
    ThreadTerminalResizeParams, ThreadUnloadParams,
};

use super::*;

impl AgentBackendBridge {
    pub(super) async fn handle_terminal(
        &self,
        method: &str,
        params: Value,
    ) -> Option<anyhow::Result<Value>> {
        Some(match method {
            "thread/terminal/read" => self.terminal_read(params).await,
            "thread/terminal/input" => self.terminal_input(params).await,
            "thread/terminal/resize" => self.terminal_resize(params).await,
            _ => return None,
        })
    }

    pub(super) fn terminal_start_model(
        &self,
        params: &ThreadStartParams,
    ) -> anyhow::Result<Option<String>> {
        anyhow::ensure!(
            params.service_tier.is_none()
                && params.tool_allowlist.is_none()
                && params.developer_instructions.is_none()
                && params.external_tools.is_none()
                && params.mcp_auth_token.is_none()
                && params.runner.is_none()
                && !params.ephemeral,
            "the interactive backend uses Claude Code's local configuration and persistent sessions",
        );
        let (backend, provider, model, reasoning) = match &params.selection {
            Some(ModelSelectChoice::Manual {
                backend,
                provider,
                model,
                reasoning,
            }) => (
                backend.clone(),
                Some(provider.clone()),
                model.clone(),
                reasoning.as_deref(),
            ),
            Some(ModelSelectChoice::Auto { .. }) => {
                anyhow::bail!("automatic model routing is unavailable for this backend")
            }
            None => (
                None,
                params.model_provider.clone(),
                params.model.clone(),
                params.reasoning.as_deref(),
            ),
        };
        let (provider, model) =
            super::model_ref::parse_backend_selection(self.backend.id(), backend, provider, model)?;
        anyhow::ensure!(
            provider
                .as_deref()
                .is_none_or(|provider| provider == "anthropic"),
            "invalid model provider for Claude Code"
        );
        anyhow::ensure!(
            reasoning.is_none_or(|value| value == "medium"),
            "use Claude Code's native controls to change effort"
        );
        Ok(model)
    }

    pub(super) async fn resume_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadResumeParams = serde_json::from_value(params)?;
        self.ensure_backend_connected(&params.thread_id).await?;
        let (history, lifecycle) = self
            .backend_history_page(ThreadHistoryReadParams {
                thread_id: params.thread_id,
                before: None,
                limit: params.limit,
                max_bytes: params.max_bytes,
            })
            .await?;
        Ok(serde_json::to_value(ThreadResumeResult {
            history,
            lifecycle,
        })?)
    }

    pub(super) async fn backend_history(&self, params: Value) -> anyhow::Result<Value> {
        let (history, _) = self
            .backend_history_page(serde_json::from_value(params)?)
            .await?;
        Ok(serde_json::to_value(history)?)
    }

    async fn backend_history_page(
        &self,
        params: ThreadHistoryReadParams,
    ) -> anyhow::Result<(
        ThreadHistoryReadResult,
        roder_api::lifecycle::TurnLifecycleSnapshot,
    )> {
        let mut read: ThreadReadResult = serde_json::from_value(
            self.read(json!({
                "threadId": params.thread_id, "includeTurns": true,
            }))
            .await?,
        )?;
        let mut before = None;
        if let Some(turns) = read
            .thread
            .as_mut()
            .and_then(|thread| thread.turns.as_mut())
        {
            let end = match params.before {
                Some(anchor) => turns
                    .iter()
                    .position(|turn| turn.id == anchor)
                    .ok_or_else(|| anyhow::anyhow!("unknown backend history cursor"))?,
                None => turns.len(),
            };
            let limit = params.limit.unwrap_or(160).clamp(1, 200);
            let max_bytes = params
                .max_bytes
                .unwrap_or(2 * 1024 * 1024)
                .clamp(1, 2 * 1024 * 1024);
            let mut start = end;
            let mut items = 0usize;
            let mut bytes = 0usize;
            for turn in turns[..end].iter().rev() {
                let next_items = items + turn.items.len().max(1);
                let next_bytes = bytes + serde_json::to_vec(turn)?.len();
                if start < end && (next_items > limit || next_bytes > max_bytes) {
                    break;
                }
                start -= 1;
                items = next_items;
                bytes = next_bytes;
            }
            before = (start > 0).then(|| turns[start].id.clone());
            *turns = turns.drain(start..end).collect();
        }
        Ok((
            ThreadHistoryReadResult {
                thread: read.thread,
                has_more: before.is_some(),
                before,
            },
            read.lifecycle,
        ))
    }

    async fn terminal_read(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadTerminalReadParams = serde_json::from_value(params)?;
        let frame = self
            .command(&params.thread_id, Command::TerminalRead)
            .await?;
        Ok(serde_json::to_value(frame)?)
    }

    async fn terminal_input(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadTerminalInputParams = serde_json::from_value(params)?;
        self.command(&params.thread_id, |reply| {
            Command::TerminalInput(params.input, reply)
        })
        .await?;
        Ok(serde_json::to_value(ThreadTerminalAck { ok: true })?)
    }

    async fn terminal_resize(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadTerminalResizeParams = serde_json::from_value(params)?;
        self.command(&params.thread_id, |reply| {
            Command::TerminalResize(params.columns, params.rows, reply)
        })
        .await?;
        Ok(serde_json::to_value(ThreadTerminalAck { ok: true })?)
    }

    pub(super) async fn unload_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadUnloadParams = serde_json::from_value(params)?;
        let _lifecycle = self.terminal_lifecycle.lock().await;
        if let Some(handle) = self.threads.write().await.remove(&params.thread_id) {
            shutdown(handle).await?;
        }
        Ok(json!({}))
    }

    pub(crate) async fn shutdown_terminals(&self) -> anyhow::Result<()> {
        if self.backend.supports_thread_lifecycle() {
            let _lifecycle = self.terminal_lifecycle.lock().await;
            let handles = std::mem::take(&mut *self.threads.write().await);
            let results = futures::future::join_all(handles.into_values().map(shutdown)).await;
            for result in results {
                result?;
            }
        }
        Ok(())
    }
}

async fn shutdown(handle: ThreadHandle) -> anyhow::Result<()> {
    let (tx, rx) = oneshot::channel();
    if handle.commands.send(Command::Shutdown(tx)).await.is_ok() {
        rx.await??;
    }
    Ok(())
}
