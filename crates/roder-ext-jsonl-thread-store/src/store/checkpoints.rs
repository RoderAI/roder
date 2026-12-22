use std::path::Path;

use anyhow::Context;
use roder_api::events::ThreadId;
use roder_api::thread::{ThreadMetadata, project_turns_from_events};
use roder_api::transcript::TranscriptItem;
use time::OffsetDateTime;
use tokio::fs;

use super::JsonlThreadStore;
use super::writer::write_metadata_file;

impl JsonlThreadStore {
    pub(super) async fn update_metadata_for_turn_item(
        &self,
        thread_id: &ThreadId,
        item: &TranscriptItem,
        event_timestamp: OffsetDateTime,
    ) -> anyhow::Result<ThreadMetadata> {
        let metadata_path = self.thread_dir(thread_id).join("metadata.json");
        let (mut metadata, count_current_item) = if metadata_path.exists() {
            let data = fs::read(&metadata_path)
                .await
                .with_context(|| format!("read thread metadata {}", metadata_path.display()))?;
            match parse_metadata_tolerant(&data) {
                Ok((metadata, _needs_repair)) => (self.with_derived_title(metadata).await?, true),
                Err(_) => (
                    self.recover_corrupt_metadata(
                        &self.thread_dir(thread_id),
                        thread_id,
                        &data,
                        event_timestamp,
                    )
                    .await
                    .with_context(|| {
                        format!("thread metadata invalid for {}", metadata_path.display())
                    })?,
                    // The rebuild already counted this item from the event log.
                    false,
                ),
            }
        } else {
            (
                self.infer_metadata_from_thread_dir(
                    &self.thread_dir(thread_id),
                    thread_id,
                    None,
                    event_timestamp,
                )
                .await?,
                false,
            )
        };
        metadata.updated_at = OffsetDateTime::now_utc();
        if count_current_item
            && matches!(
                item,
                TranscriptItem::UserMessage(_) | TranscriptItem::AssistantMessage(_)
            )
        {
            metadata.message_count = metadata.message_count.saturating_add(1);
        }
        if metadata
            .title
            .as_ref()
            .is_none_or(|title| title.trim().is_empty())
            && let TranscriptItem::UserMessage(message) = item
        {
            metadata.title = title_from_user_text(&message.text);
        }
        write_metadata_file(&metadata_path, &metadata).await?;
        Ok(metadata)
    }

    pub(super) async fn load_or_infer_metadata(
        &self,
        dir: &Path,
        thread_id: &ThreadId,
    ) -> anyhow::Result<ThreadMetadata> {
        let metadata_path = dir.join("metadata.json");
        if metadata_path.exists() {
            let data = fs::read(&metadata_path)
                .await
                .with_context(|| format!("read thread metadata {}", metadata_path.display()))?;
            match parse_metadata_tolerant(&data) {
                Ok((metadata, needs_repair)) => {
                    let metadata = self.with_derived_title(metadata).await?;
                    if needs_repair {
                        self.repair_metadata_file(&metadata_path, &metadata).await;
                    }
                    return Ok(metadata);
                }
                Err(_) => {
                    let metadata = self
                        .recover_corrupt_metadata(dir, thread_id, &data, OffsetDateTime::now_utc())
                        .await
                        .with_context(|| {
                            format!("thread metadata invalid for {}", metadata_path.display())
                        })?;
                    self.repair_metadata_file(&metadata_path, &metadata).await;
                    return Ok(metadata);
                }
            }
        }

        let metadata = self
            .infer_metadata_from_thread_dir(dir, thread_id, None, OffsetDateTime::now_utc())
            .await?;
        self.repair_metadata_file(&metadata_path, &metadata).await;
        Ok(metadata)
    }

    pub(super) async fn infer_metadata_from_thread_dir(
        &self,
        dir: &Path,
        thread_id: &ThreadId,
        current_item: Option<&TranscriptItem>,
        fallback_timestamp: OffsetDateTime,
    ) -> anyhow::Result<ThreadMetadata> {
        let events = self.load_events(thread_id).await.unwrap_or_default();
        let turns = project_turns_from_events(thread_id, &events);
        let mut first_timestamp = events
            .first()
            .map(|event| event.timestamp)
            .unwrap_or(fallback_timestamp);
        let mut last_timestamp = events
            .last()
            .map(|event| event.timestamp)
            .unwrap_or(fallback_timestamp);
        let mut message_count = 0u32;
        let mut title = None;

        for turn in &turns {
            if turn.created_at < first_timestamp {
                first_timestamp = turn.created_at;
            }
            if let Some(completed_at) = turn.completed_at
                && completed_at > last_timestamp
            {
                last_timestamp = completed_at;
            }
            for item in &turn.items {
                accumulate_item_stats(item, &mut message_count, &mut title);
            }
        }
        if let Some(item) = current_item {
            accumulate_item_stats(item, &mut message_count, &mut title);
        }

        Ok(ThreadMetadata {
            thread_id: thread_id.clone(),
            title,
            workspace: infer_workspace_for_recovered_thread(dir),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner_destination: None,
            runner_state: None,
            runner_binding: None,
            parent_thread_id: None,
            forked_from_turn_id: None,
            workspace_fork: None,
            created_at: first_timestamp,
            updated_at: last_timestamp,
            message_count,
            usage: None,
        })
    }

    async fn repair_metadata_file(&self, metadata_path: &Path, metadata: &ThreadMetadata) {
        let _ = write_metadata_file(metadata_path, metadata).await;
    }

    async fn with_derived_title(
        &self,
        mut metadata: ThreadMetadata,
    ) -> anyhow::Result<ThreadMetadata> {
        if metadata
            .title
            .as_ref()
            .is_some_and(|title| !title.trim().is_empty())
        {
            return Ok(metadata);
        }
        let Ok(events) = self.load_events(&metadata.thread_id).await else {
            return Ok(metadata);
        };
        let turns = project_turns_from_events(&metadata.thread_id, &events);
        for turn in turns {
            for item in turn.items {
                if let TranscriptItem::UserMessage(message) = item
                    && let Some(title) = title_from_user_text(&message.text)
                {
                    metadata.title = Some(title);
                    return Ok(metadata);
                }
            }
        }
        Ok(metadata)
    }
}

fn accumulate_item_stats(
    item: &TranscriptItem,
    message_count: &mut u32,
    title: &mut Option<String>,
) {
    if matches!(
        item,
        TranscriptItem::UserMessage(_) | TranscriptItem::AssistantMessage(_)
    ) {
        *message_count = message_count.saturating_add(1);
    }
    if title.is_none()
        && let TranscriptItem::UserMessage(message) = item
    {
        *title = title_from_user_text(&message.text);
    }
}

pub(super) fn parse_metadata_tolerant(data: &[u8]) -> serde_json::Result<(ThreadMetadata, bool)> {
    match serde_json::from_slice::<ThreadMetadata>(data) {
        Ok(metadata) => Ok((metadata, false)),
        Err(strict_err) => {
            let mut deserializer = serde_json::Deserializer::from_slice(data);
            match serde::Deserialize::deserialize(&mut deserializer) {
                Ok(metadata) => Ok((metadata, true)),
                Err(_) => Err(strict_err),
            }
        }
    }
}

pub(super) fn title_from_user_text(text: &str) -> Option<String> {
    let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.is_empty() {
        None
    } else {
        Some(truncate_chars(&folded, 72))
    }
}

fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    if max <= 3 {
        return value.chars().take(max).collect();
    }
    let mut out = value.chars().take(max - 3).collect::<String>();
    out.push_str("...");
    out
}

fn infer_workspace_for_recovered_thread(dir: &Path) -> String {
    std::env::current_dir()
        .unwrap_or_else(|_| dir.to_path_buf())
        .display()
        .to_string()
}
