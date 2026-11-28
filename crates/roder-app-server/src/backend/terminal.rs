use roder_protocol::{
    ModelSelectChoice, ThreadHistoryReadResult, ThreadResumeParams, ThreadResumeResult,
    ThreadTerminalAck, ThreadTerminalInputParams, ThreadTerminalReadParams,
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
        let (provider, model, reasoning) = match &params.selection {
            Some(ModelSelectChoice::Manual {
                provider,
                model,
                reasoning,
            }) => (Some(provider.as_str()), model.clone(), reasoning.as_deref()),
            Some(ModelSelectChoice::Auto { .. }) => {
                anyhow::bail!("automatic model routing is unavailable for this backend")
            }
            None => (
                params.model_provider.as_deref(),
                params.model.clone(),
                params.reasoning.as_deref(),
            ),
        };
        anyhow::ensure!(
            provider.is_none_or(|provider| provider == self.backend.id()),
            "invalid model provider for Claude Code"
        );
        anyhow::ensure!(
            reasoning.is_none_or(|value| value == "medium"),
            "use Claude Code's native controls to change effort"
        );
        Ok(model)
    }

    pub(super) async fn resume_terminal(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadResumeParams = serde_json::from_value(params)?;
        let read: ThreadReadResult =
            serde_json::from_value(self.read(json!({"threadId": params.thread_id})).await?)?;
        Ok(serde_json::to_value(ThreadResumeResult {
            history: ThreadHistoryReadResult {
                thread: read.thread,
                before: None,
                has_more: false,
            },
            lifecycle: read.lifecycle,
        })?)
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

    pub(super) async fn unload_terminal(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadUnloadParams = serde_json::from_value(params)?;
        let _lifecycle = self.terminal_lifecycle.lock().await;
        if let Some(handle) = self.threads.write().await.remove(&params.thread_id) {
            shutdown(handle).await?;
        }
        Ok(json!({}))
    }

    pub(crate) async fn shutdown_terminals(&self) -> anyhow::Result<()> {
        if self.backend.has_terminal() {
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
