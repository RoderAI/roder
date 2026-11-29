use roder_protocol::{
    ThreadQueueModesParams, ThreadQueueModesResult, ThreadSetQueueModesParams,
    TurnClearQueueParams, TurnClearQueueResult,
};
use serde_json::Value;

use super::{AgentBackendBridge, Command};

impl AgentBackendBridge {
    pub(super) async fn clear_turn_queue(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnClearQueueParams = serde_json::from_value(params)?;
        let cleared_queue = self
            .command(&params.thread_id, |reply| {
                Command::ClearQueue(params.expected_turn_id.clone(), reply)
            })
            .await?;
        Ok(serde_json::to_value(TurnClearQueueResult {
            turn_id: params.expected_turn_id,
            cleared_queue,
        })?)
    }

    pub(super) async fn queue_modes(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadQueueModesParams = serde_json::from_value(params)?;
        let modes = self.command(&params.thread_id, Command::QueueModes).await?;
        Ok(serde_json::to_value(ThreadQueueModesResult {
            thread_id: params.thread_id,
            modes,
        })?)
    }

    pub(super) async fn set_queue_modes(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadSetQueueModesParams = serde_json::from_value(params)?;
        anyhow::ensure!(
            params.modes.steering_mode.is_some() || params.modes.follow_up_mode.is_some(),
            "specify at least one queue mode"
        );
        let modes = self
            .command(&params.thread_id, |reply| {
                Command::SetQueueModes(params.modes, reply)
            })
            .await?;
        Ok(serde_json::to_value(ThreadQueueModesResult {
            thread_id: params.thread_id,
            modes,
        })?)
    }
}
