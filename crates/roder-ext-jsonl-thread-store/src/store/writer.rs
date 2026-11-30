use std::path::Path;

use anyhow::Context;
use roder_api::events::ThreadId;
use roder_api::thread::{ThreadItemEvent, ThreadMetadata};
use serde::Serialize;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;

use super::JsonlThreadStore;

impl JsonlThreadStore {
    pub(super) async fn write_item_event(
        &self,
        thread_id: &ThreadId,
        item_event: &ThreadItemEvent,
    ) -> anyhow::Result<()> {
        self.ensure_thread_not_archived(thread_id)?;
        let file_path = self.thread_dir(thread_id).join("item_events.jsonl");
        append_jsonl_line(&file_path, item_event, false, "item event").await
    }
}

pub(super) async fn append_jsonl_line<T: Serialize>(
    file_path: &Path,
    record: &T,
    sync_data: bool,
    label: &str,
) -> anyhow::Result<()> {
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent)
            .await
            .with_context(|| format!("create thread directory {}", parent.display()))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file_path)
        .await
        .with_context(|| format!("open {label} log {}", file_path.display()))?;
    let mut line =
        serde_json::to_vec(record).with_context(|| format!("serialize {label} record"))?;
    line.push(b'\n');
    file.write_all(&line)
        .await
        .with_context(|| format!("append {label} record to {}", file_path.display()))?;
    if sync_data {
        file.sync_data()
            .await
            .with_context(|| format!("sync {label} record to {}", file_path.display()))?;
    } else {
        // Tokio may still have a background write after write_all returns.
        // Delivery after append must survive process exit, not just task cancellation.
        file.flush()
            .await
            .with_context(|| format!("flush {label} record"))?;
    }
    Ok(())
}

pub(super) async fn write_metadata_file(
    metadata_path: &Path,
    metadata: &ThreadMetadata,
) -> anyhow::Result<()> {
    write_atomic_json(metadata_path, metadata, "thread metadata").await
}

pub(super) async fn write_atomic_json<T: Serialize>(
    path: &Path,
    value: &T,
    label: &str,
) -> anyhow::Result<()> {
    let serialized =
        serde_json::to_vec_pretty(value).with_context(|| format!("serialize {label}"))?;
    let parent = path
        .parent()
        .with_context(|| format!("{label} path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .await
        .with_context(|| format!("create directory {}", parent.display()))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("data.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp_path, serialized)
        .await
        .with_context(|| format!("write {label} temp {}", tmp_path.display()))?;
    if let Err(err) = fs::rename(&tmp_path, path).await {
        let _ = fs::remove_file(&tmp_path).await;
        return Err(err).with_context(|| {
            format!(
                "replace {label} {} with {}",
                path.display(),
                tmp_path.display()
            )
        });
    }
    Ok(())
}
