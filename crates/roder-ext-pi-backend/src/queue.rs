use anyhow::{Context, ensure};
use roder_api::backend::{BackendQueueModes, BackendQueueModesUpdate};
use serde_json::json;

use crate::rpc::Rpc;

pub(crate) async fn modes(rpc: &mut Rpc, thread_id: &str) -> anyhow::Result<BackendQueueModes> {
    let state = rpc.request(json!({"type":"get_state"})).await?;
    ensure!(
        state["sessionId"] == thread_id,
        "Pi reported queue modes for a different session"
    );
    serde_json::from_value(state).context("Pi did not report valid queue modes")
}

pub(crate) async fn set_modes(
    rpc: &mut Rpc,
    thread_id: &str,
    update: BackendQueueModesUpdate,
) -> anyhow::Result<BackendQueueModes> {
    if let Some(mode) = update.steering_mode {
        rpc.request(json!({"type":"set_steering_mode","mode":mode}))
            .await?;
    }
    if let Some(mode) = update.follow_up_mode {
        rpc.request(json!({"type":"set_follow_up_mode","mode":mode}))
            .await?;
    }
    modes(rpc, thread_id).await
}
