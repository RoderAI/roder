use anyhow::{Context, ensure};
use roder_api::backend::{BackendSessionEntries, BackendSessionEntry, BackendSessionLabelUpdate};
use serde_json::{Value, json};

use crate::rpc::Rpc;

pub(crate) async fn read(
    rpc: &mut Rpc,
    cursor: Option<&str>,
    limit: usize,
) -> anyhow::Result<BackendSessionEntries> {
    let mut request = json!({"type":"get_entries"});
    if let Some(cursor) = cursor {
        request["since"] = json!(cursor);
    }
    let result = rpc.request(request).await?;
    project(&result, limit)
}

fn project(result: &Value, limit: usize) -> anyhow::Result<BackendSessionEntries> {
    ensure!(limit > 0, "native session entry limit must be positive");
    let records = result["entries"]
        .as_array()
        .context("Pi did not return native session entries")?;
    let entries = records
        .iter()
        .take(limit)
        .map(entry)
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(BackendSessionEntries {
        next_cursor: if records.len() > entries.len() {
            entries.last().map(|entry| entry.id.clone())
        } else {
            None
        },
        leaf_id: string(result, "leafId"),
        entries,
    })
}

fn entry(value: &Value) -> anyhow::Result<BackendSessionEntry> {
    let id = string(value, "id").context("Pi session entry omitted its ID")?;
    let kind = value["type"]
        .as_str()
        .filter(|kind| {
            matches!(
                *kind,
                "message"
                    | "model_change"
                    | "thinking_level_change"
                    | "usage"
                    | "compaction"
                    | "context_edit"
                    | "branch_summary"
                    | "custom"
                    | "custom_message"
                    | "label"
                    | "session_info"
            )
        })
        .unwrap_or("other");
    Ok(BackendSessionEntry {
        id,
        parent_id: string(value, "parentId"),
        kind: kind.into(),
        timestamp: string(value, "timestamp"),
        role: match value["message"]["role"].as_str() {
            Some(role @ ("user" | "assistant" | "toolResult" | "custom" | "bashExecution")) => {
                Some(role.into())
            }
            _ => None,
        },
        label_update: (kind == "label")
            .then(|| {
                string(value, "targetId").map(|target_id| BackendSessionLabelUpdate {
                    target_id,
                    label: value["label"]
                        .as_str()
                        .map(|label| label.chars().take(512).collect()),
                })
            })
            .flatten(),
    })
}

fn string(value: &Value, field: &str) -> Option<String> {
    value[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
