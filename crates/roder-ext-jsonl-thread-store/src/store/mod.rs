use std::path::{Path, PathBuf};
use std::sync::Arc;

use roder_api::events::{EventEnvelope, RoderEvent, ThreadId};
use roder_api::extension_state::ExtensionStateRecord;
use roder_api::thread::{
    ThreadItemEvent, ThreadItemEventKind, ThreadListOptions, ThreadListPage, ThreadMetadata,
    ThreadSnapshot, ThreadStore, ThreadStoreFactory, project_turns_from_events,
    validate_thread_workspace,
};

mod checkpoints;
mod index;
mod metadata_recovery;
mod reader;
mod removal;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_recovery;
mod writer;

#[cfg(test)]
use index::THREAD_INDEX_FILE;
use index::ThreadIndexChange;
use writer::{append_jsonl_line, write_metadata_file};

pub(crate) const HISTORY_DELTA_INTERVAL: u64 = 64;

pub struct JsonlThreadStore {
    pub base_path: PathBuf,
}

impl JsonlThreadStore {
    pub(super) fn thread_dir(&self, thread_id: &ThreadId) -> PathBuf {
        self.base_path.join(thread_id)
    }

    pub(super) fn archived_thread_dir(&self, thread_id: &ThreadId) -> PathBuf {
        archived_threads_root(&self.base_path).join(thread_id)
    }

    pub(super) fn ensure_thread_not_archived(&self, thread_id: &ThreadId) -> anyhow::Result<()> {
        if self.archived_thread_dir(thread_id).try_exists()? {
            anyhow::bail!("thread {thread_id} has been archived");
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ThreadStore for JsonlThreadStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "jsonl-thread-store".to_string()
    }

    fn local_thread_root(&self) -> Option<PathBuf> {
        Some(self.base_path.clone())
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        self.update_thread_metadata(metadata).await
    }

    async fn replace_prompt_title(
        &self,
        id: &ThreadId,
        first_message: &str,
        title: &str,
    ) -> anyhow::Result<bool> {
        let id = id.clone();
        let fallback = checkpoints::title_from_user_text(first_message);
        let title = title.to_owned();
        self.mutate_thread_index(move |store| async move {
            let Some(mut metadata) = store.load_thread_metadata(&id).await? else {
                return Ok((false, ThreadIndexChange::None));
            };
            if metadata.title != fallback
                || fallback.is_none()
                || metadata.parent_thread_id.is_some()
            {
                return Ok((false, ThreadIndexChange::None));
            }
            metadata.title = Some(title);
            write_metadata_file(&store.thread_dir(&id).join("metadata.json"), &metadata).await?;
            Ok((true, ThreadIndexChange::upsert(&metadata)))
        })
        .await
    }

    async fn update_thread_metadata(
        &self,
        metadata: ThreadMetadata,
    ) -> anyhow::Result<ThreadMetadata> {
        validate_thread_workspace(&metadata.workspace)?;
        self.mutate_thread_index(move |store| async move {
            store.ensure_thread_not_archived(&metadata.thread_id)?;
            let metadata_path = store.thread_dir(&metadata.thread_id).join("metadata.json");
            write_metadata_file(&metadata_path, &metadata).await?;
            let change = ThreadIndexChange::upsert(&metadata);
            Ok((metadata, change))
        })
        .await
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        Ok(self
            .list_threads_page(ThreadListOptions::default())
            .await?
            .threads)
    }

    async fn list_threads_page(
        &self,
        options: ThreadListOptions,
    ) -> anyhow::Result<ThreadListPage> {
        self.list_indexed_threads(options).await
    }

    async fn load_thread(&self, thread_id: &ThreadId) -> anyhow::Result<Option<ThreadSnapshot>> {
        let dir = self.thread_dir(thread_id);
        if !dir.exists() {
            return Ok(None);
        }
        let events = if dir.join("metadata.json").exists() {
            None
        } else {
            match self.load_events(thread_id).await {
                Ok(events) => Some(events),
                Err(_) => return Ok(None),
            }
        };
        let metadata = Some(self.load_or_infer_metadata(&dir, thread_id).await?);
        let events = match events {
            Some(events) => events,
            None => self.load_events(thread_id).await?,
        };
        let turns = project_turns_from_events(thread_id, &events);
        let item_events = self.load_item_events(thread_id).await?;
        let extension_states = self.read_extension_states(thread_id).await?;
        Ok(Some(ThreadSnapshot {
            metadata,
            events,
            turns,
            item_events,
            extension_states,
        }))
    }

    async fn load_thread_metadata(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Option<ThreadMetadata>> {
        let dir = self.thread_dir(thread_id);
        if !dir.exists() {
            return Ok(None);
        }
        if !dir.join("metadata.json").exists() && self.load_events(thread_id).await.is_err() {
            return Ok(None);
        }
        Ok(Some(self.load_or_infer_metadata(&dir, thread_id).await?))
    }

    async fn load_extension_states(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Vec<ExtensionStateRecord>> {
        self.read_extension_states(thread_id).await
    }

    async fn validate_thread_mutation(
        &self,
        id: &ThreadId,
        mutation: roder_api::thread::ThreadMutation,
    ) -> anyhow::Result<()> {
        self.check_thread_mutation(id, mutation).await
    }

    async fn archive_thread(&self, thread_id: &ThreadId) -> anyhow::Result<bool> {
        self.remove_saved_thread(thread_id, removal::Disposition::Archive)
            .await
    }

    async fn delete_thread(&self, thread_id: &ThreadId) -> anyhow::Result<bool> {
        self.remove_saved_thread(thread_id, removal::Disposition::Delete)
            .await
    }

    async fn append_event(
        &self,
        thread_id: &ThreadId,
        envelope: &EventEnvelope,
    ) -> anyhow::Result<()> {
        self.ensure_thread_not_archived(thread_id)?;
        let dir = self.thread_dir(thread_id);
        let file_path = dir.join("events.jsonl");
        append_jsonl_line(&file_path, envelope, false, "event").await?;
        if let RoderEvent::TranscriptItemAppended(event) = &envelope.event
            && let Some(item) = &event.item
        {
            let thread_id = thread_id.clone();
            let item = item.clone();
            let timestamp = envelope.timestamp;
            self.mutate_thread_index(move |store| async move {
                store.ensure_thread_not_archived(&thread_id)?;
                let metadata = store
                    .update_metadata_for_turn_item(&thread_id, &item, timestamp)
                    .await?;
                Ok(((), ThreadIndexChange::upsert(&metadata)))
            })
            .await?;
        }
        if matches!(
            envelope.event,
            RoderEvent::TurnStarted(_)
                | RoderEvent::TranscriptItemAppended(_)
                | RoderEvent::TurnCompleted(_)
                | RoderEvent::TurnFailed(_)
                | RoderEvent::TurnInterrupted(_)
        ) {
            crate::history::sync(dir).await?;
        }
        Ok(())
    }

    async fn append_item_event(
        &self,
        thread_id: &ThreadId,
        item_event: &ThreadItemEvent,
    ) -> anyhow::Result<()> {
        self.write_item_event(thread_id, item_event).await?;
        // JSONL is flushed for every event. Avoid reopening SQLite and committing
        // a transaction per token. History reads always catch up from JSONL, and
        // the thread-local sequence bounds the backlog even on long streams.
        if matches!(item_event.event, ThreadItemEventKind::ItemDelta { .. })
            && !item_event.seq.is_multiple_of(HISTORY_DELTA_INTERVAL)
        {
            return Ok(());
        }
        crate::history::sync(self.thread_dir(thread_id)).await
    }

    async fn read_history_page(
        &self,
        thread_id: &ThreadId,
        options: roder_api::thread::ThreadHistoryReadOptions,
    ) -> anyhow::Result<Option<roder_api::thread::ThreadHistoryPage>> {
        crate::history::read(self.thread_dir(thread_id), thread_id.clone(), options).await
    }

    async fn append_extension_state(
        &self,
        thread_id: &ThreadId,
        record: &ExtensionStateRecord,
    ) -> anyhow::Result<()> {
        self.ensure_thread_not_archived(thread_id)?;
        let file_path = self.thread_dir(thread_id).join("extension_state.jsonl");
        append_jsonl_line(&file_path, record, true, "extension state").await
    }
}

pub(super) fn archived_threads_root(active_threads_root: &Path) -> PathBuf {
    active_threads_root
        .parent()
        .map(|parent| parent.join("archived_threads"))
        .unwrap_or_else(|| active_threads_root.with_file_name("archived_threads"))
}

pub(super) fn is_thread_directory_without_metadata(dir: &Path) -> bool {
    !dir.join("metadata.json").exists()
}

pub struct JsonlThreadStoreFactory {
    pub base_path: PathBuf,
}

impl ThreadStoreFactory for JsonlThreadStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "jsonl-thread-store".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(JsonlThreadStore {
            base_path: self.base_path.clone(),
        })
    }
}
