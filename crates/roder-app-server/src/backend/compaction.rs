use roder_protocol::{ThreadCompactParams, ThreadCompactResult};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn compact_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadCompactParams = serde_json::from_value(params)?;
        let outcome = self
            .command(&params.thread_id, |reply| {
                Command::Compact(params.preserve_hint, reply)
            })
            .await?;
        Ok(serde_json::to_value(ThreadCompactResult {
            compacted: outcome.compacted,
            reason: outcome.reason,
            estimated_tokens_before: outcome.estimated_tokens_before,
            estimated_tokens_after: outcome.estimated_tokens_after,
        })?)
    }
}
