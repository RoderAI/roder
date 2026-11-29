use roder_api::backend::BackendAutomationUpdate;
use roder_protocol::{
    ThreadAutomationSettingsParams, ThreadAutomationSettingsResult,
    ThreadSetAutomationSettingsParams,
};
use serde_json::Value;

use super::{AgentBackendBridge, Command};
use roder_protocol::{TurnAbortRetryParams, TurnAbortRetryResult};

impl AgentBackendBridge {
    pub(super) async fn abort_turn_retry(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnAbortRetryParams = serde_json::from_value(params)?;
        self.command(&params.thread_id, |reply| {
            Command::AbortRetry(params.expected_turn_id.clone(), reply)
        })
        .await?;
        Ok(serde_json::to_value(TurnAbortRetryResult {
            turn_id: params.expected_turn_id,
        })?)
    }

    pub(super) async fn automation_settings(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadAutomationSettingsParams = serde_json::from_value(params)?;
        self.backend_automation(params.thread_id, None).await
    }

    pub(super) async fn set_automation_settings(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadSetAutomationSettingsParams = serde_json::from_value(params)?;
        anyhow::ensure!(
            params.settings.auto_compaction_enabled.is_some()
                || params.settings.auto_retry_enabled.is_some(),
            "specify at least one automation setting"
        );
        self.backend_automation(params.thread_id, Some(params.settings))
            .await
    }

    async fn backend_automation(
        &self,
        thread_id: String,
        update: Option<BackendAutomationUpdate>,
    ) -> anyhow::Result<Value> {
        let settings = self
            .command(&thread_id, |reply| Command::Automation(update, reply))
            .await?;
        Ok(serde_json::to_value(ThreadAutomationSettingsResult {
            thread_id,
            settings,
        })?)
    }
}
