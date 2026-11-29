use anyhow::{Context, ensure};
use roder_api::backend::{BackendAutomation, BackendAutomationUpdate};
use serde_json::json;

use crate::rpc::Rpc;

pub(crate) async fn settings(
    rpc: &mut Rpc,
    thread_id: &str,
    confirmed_retry: &mut Option<bool>,
    update: Option<BackendAutomationUpdate>,
) -> anyhow::Result<BackendAutomation> {
    if let Some(update) = update {
        if let Some(enabled) = update.auto_compaction_enabled {
            rpc.request(json!({"type":"set_auto_compaction","enabled":enabled}))
                .await?;
        }
        if let Some(enabled) = update.auto_retry_enabled {
            rpc.request(json!({"type":"set_auto_retry","enabled":enabled}))
                .await?;
            *confirmed_retry = Some(enabled);
        }
    }
    let state = rpc.request(json!({"type":"get_state"})).await?;
    ensure!(
        state["sessionId"] == thread_id,
        "Pi reported settings for a different session"
    );
    Ok(BackendAutomation {
        auto_compaction_enabled: state["autoCompactionEnabled"]
            .as_bool()
            .context("Pi did not report its automatic compaction setting")?,
        auto_retry_enabled: state["autoRetryEnabled"].as_bool().or(*confirmed_retry),
    })
}
