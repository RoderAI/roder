use roder_protocol::{ThreadExportParams, ThreadExportResult};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn export_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadExportParams = serde_json::from_value(params)?;
        let html = self.command(&params.thread_id, Command::ExportHtml).await?;
        Ok(serde_json::to_value(ThreadExportResult {
            thread_id: params.thread_id,
            html,
        })?)
    }
}
