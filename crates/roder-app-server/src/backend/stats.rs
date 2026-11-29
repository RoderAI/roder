use roder_protocol::{ThreadStatsParams, ThreadStatsResult};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn backend_stats(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadStatsParams = serde_json::from_value(params)?;
        let stats = self.command(&params.thread_id, Command::Stats).await?;
        Ok(serde_json::to_value(ThreadStatsResult {
            thread_id: params.thread_id,
            stats,
        })?)
    }
}
