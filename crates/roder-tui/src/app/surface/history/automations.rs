//! Thread automations shown and managed from the project sidebar.
use std::collections::{HashMap, HashSet};

use roder_api::automations::AutomationDefinition;
use roder_protocol::{
    AutomationsDeleteParams, AutomationsDeleteResult, AutomationsListParams, AutomationsListResult,
    AutomationsUpdateParams, AutomationsUpdatePatch, AutomationsUpdateResult, JsonRpcNotification,
};

use super::NativeThread;
use crate::app::{AppClient, rpc::thread_request};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAutomation {
    pub name: String,
    /// For example "Every 5 hours".
    pub cadence: String,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeAutomationChange {
    Pause,
    Resume,
    Delete,
}

async fn list(client: &impl AppClient) -> anyhow::Result<Vec<AutomationDefinition>> {
    let params = AutomationsListParams::default();
    let result: AutomationsListResult = thread_request(client, "automations/list", params).await?;
    Ok(result.automations)
}

pub(super) async fn load(
    client: &impl AppClient,
    backend: &str,
) -> HashMap<String, Vec<NativeAutomation>> {
    let mut threads = HashMap::<_, Vec<_>>::new();
    // Only Roder's own threads have the tool. The thread list must still load
    // when an older remote server or a locked store cannot answer.
    if backend != "roder" {
        return threads;
    }
    for automation in list(client).await.unwrap_or_default() {
        if let Some(thread) = automation.thread_id {
            threads.entry(thread).or_default().push(NativeAutomation {
                name: automation.name,
                cadence: automation.schedule.label(),
                paused: !automation.enabled,
            });
        }
    }
    threads
}

pub(super) fn threads(list: &[NativeThread]) -> HashSet<String> {
    list.iter()
        .filter(|t| !t.automations.is_empty())
        .map(|t| t.id.clone())
        .collect()
}

/// The agent changed a schedule, or a scheduled thread started or finished.
pub(super) fn affects(notification: &JsonRpcNotification, automated: &HashSet<String>) -> bool {
    let params = &notification.params;
    match notification.method.as_str() {
        "item/completed" => params["event"]["item"]["toolName"]
            .as_str()
            .is_some_and(|name| name.ends_with("automation_update")),
        "turn/started" | "turn/completed" => params["threadId"]
            .as_str()
            .is_some_and(|id| automated.contains(id)),
        _ => false,
    }
}

pub(super) async fn change(
    client: &impl AppClient,
    thread_id: &str,
    change: NativeAutomationChange,
) -> anyhow::Result<()> {
    for automation in list(client).await? {
        if automation.thread_id.as_deref() != Some(thread_id) {
            continue;
        }
        let automation_id = automation.id;
        if change == NativeAutomationChange::Delete {
            let params = AutomationsDeleteParams { automation_id };
            let _: AutomationsDeleteResult =
                thread_request(client, "automations/delete", params).await?;
            continue;
        }
        let enabled = change == NativeAutomationChange::Resume;
        if automation.enabled != enabled {
            let params = AutomationsUpdateParams {
                automation_id,
                patch: AutomationsUpdatePatch {
                    enabled: Some(enabled),
                    ..Default::default()
                },
            };
            let _: AutomationsUpdateResult =
                thread_request(client, "automations/update", params).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_schedule_changes_and_scheduled_threads_refresh_the_sidebar() {
        let automated = HashSet::from(["a".to_owned()]);
        let check = |method: &str, params| {
            let notification = JsonRpcNotification {
                jsonrpc: "2.0".into(),
                method: method.into(),
                params,
            };
            affects(&notification, &automated)
        };
        let tool = |name| json!({"event":{"item":{"type":"toolExecution","toolName":name}}});
        assert!(check("item/completed", tool("automation_update")));
        assert!(!check("item/completed", tool("shell")));
        assert!(check("turn/completed", json!({"threadId":"a"})));
        assert!(!check("turn/completed", json!({"threadId":"b"})));
        assert!(!check("item/delta", tool("automation_update")));
    }
}
