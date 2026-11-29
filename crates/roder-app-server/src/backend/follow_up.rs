use roder_protocol::{TurnFollowUpParams, TurnFollowUpResult};
use serde_json::Value;

use super::{AgentBackendBridge, Command, backend_message};

impl AgentBackendBridge {
    pub(super) async fn turn_follow_up(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnFollowUpParams = serde_json::from_value(params)?;
        let message = backend_message(params.prompt, params.input)?;
        let disposition = self
            .command(&params.thread_id, |reply| {
                Command::FollowUp(params.expected_turn_id.clone(), message, reply)
            })
            .await?;
        Ok(serde_json::to_value(TurnFollowUpResult {
            turn_id: params.expected_turn_id,
            disposition,
        })?)
    }
}
