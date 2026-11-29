use roder_protocol::{ThreadRenameParams, ThreadRenameResult};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn rename_backend(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadRenameParams = serde_json::from_value(params)?;
        let name = self
            .command(&params.thread_id, |reply| {
                Command::Rename(params.name, reply)
            })
            .await?;
        Ok(serde_json::to_value(ThreadRenameResult {
            thread_id: params.thread_id,
            name,
        })?)
    }
}
