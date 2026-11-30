use super::*;

pub(crate) struct FailingThreadStoreFactory;

pub(crate) struct FailingThreadStore;

#[derive(Clone, Default)]
pub(crate) struct FailingItemEventThreadStoreFactory {
    pub(crate) snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

pub(crate) struct FailingItemEventThreadStore {
    pub(crate) snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

#[derive(Clone, Default)]
pub(crate) struct RecordingThreadStoreFactory {
    pub(crate) snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

pub(crate) struct RecordingThreadStore {
    pub(crate) snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

impl ThreadStoreFactory for FailingThreadStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "failing".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(FailingThreadStore)
    }
}

#[async_trait::async_trait]
impl ThreadStore for FailingThreadStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "failing".to_string()
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        Ok(metadata)
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        anyhow::bail!(
            "parse thread metadata /tmp/roder/threads/bad/metadata.json: trailing characters at line 1 column 450"
        );
    }

    async fn load_thread(
        &self,
        _thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Option<ThreadSnapshot>> {
        anyhow::bail!("full thread load should not be used for metadata-only reads")
    }

    async fn load_thread_metadata(
        &self,
        thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Option<ThreadMetadata>> {
        Ok(Some(ThreadMetadata {
            thread_id: thread_id.clone(),
            title: Some("Metadata only".to_string()),
            workspace: std::env::current_dir()?.display().to_string(),
            workspace_id: None,
            root_id: None,
            provider: Some(PROVIDER_MOCK.to_string()),
            model: Some("mock".to_string()),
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
            created_at: time::OffsetDateTime::UNIX_EPOCH,
            updated_at: time::OffsetDateTime::UNIX_EPOCH,
            message_count: 0,
            usage: None,
        }))
    }

    async fn load_extension_states(
        &self,
        _thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Vec<roder_api::extension_state::ExtensionStateRecord>> {
        Ok(Vec::new())
    }

    async fn append_event(
        &self,
        _thread_id: &roder_api::events::ThreadId,
        _envelope: &roder_api::events::EventEnvelope,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

impl ThreadStoreFactory for FailingItemEventThreadStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "failing_item_events".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(FailingItemEventThreadStore {
            snapshots: Arc::clone(&self.snapshots),
        })
    }
}

#[async_trait::async_trait]
impl ThreadStore for FailingItemEventThreadStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "failing_item_events".to_string()
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        self.snapshots.lock().await.insert(
            metadata.thread_id.clone(),
            ThreadSnapshot {
                metadata: Some(metadata.clone()),
                events: Vec::new(),
                turns: Vec::new(),
                item_events: Vec::new(),
                extension_states: Vec::new(),
            },
        );
        Ok(metadata)
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        Ok(self
            .snapshots
            .lock()
            .await
            .values()
            .filter_map(|snapshot| snapshot.metadata.clone())
            .collect())
    }

    async fn load_thread(
        &self,
        thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Option<ThreadSnapshot>> {
        Ok(self.snapshots.lock().await.get(thread_id).cloned())
    }

    async fn append_event(
        &self,
        thread_id: &roder_api::events::ThreadId,
        envelope: &roder_api::events::EventEnvelope,
    ) -> anyhow::Result<()> {
        if let Some(snapshot) = self.snapshots.lock().await.get_mut(thread_id) {
            snapshot.events.push(envelope.clone());
        }
        Ok(())
    }

    async fn append_item_event(
        &self,
        _thread_id: &roder_api::events::ThreadId,
        _item_event: &roder_api::thread::ThreadItemEvent,
    ) -> anyhow::Result<()> {
        anyhow::bail!("append item event failed")
    }
}

impl ThreadStoreFactory for RecordingThreadStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "recording".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(RecordingThreadStore {
            snapshots: Arc::clone(&self.snapshots),
        })
    }
}

#[async_trait::async_trait]
impl ThreadStore for RecordingThreadStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "recording".to_string()
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        self.snapshots.lock().await.insert(
            metadata.thread_id.clone(),
            ThreadSnapshot {
                metadata: Some(metadata.clone()),
                events: Vec::new(),
                turns: Vec::new(),
                item_events: Vec::new(),
                extension_states: Vec::new(),
            },
        );
        Ok(metadata)
    }

    async fn update_thread_metadata(
        &self,
        metadata: ThreadMetadata,
    ) -> anyhow::Result<ThreadMetadata> {
        if let Some(snapshot) = self.snapshots.lock().await.get_mut(&metadata.thread_id) {
            snapshot.metadata = Some(metadata.clone());
        }
        Ok(metadata)
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        Ok(self
            .snapshots
            .lock()
            .await
            .values()
            .filter_map(|snapshot| snapshot.metadata.clone())
            .collect())
    }

    async fn load_thread(
        &self,
        thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Option<ThreadSnapshot>> {
        Ok(self.snapshots.lock().await.get(thread_id).cloned())
    }

    async fn archive_thread(
        &self,
        thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<bool> {
        Ok(self.snapshots.lock().await.remove(thread_id).is_some())
    }

    async fn append_event(
        &self,
        thread_id: &roder_api::events::ThreadId,
        envelope: &roder_api::events::EventEnvelope,
    ) -> anyhow::Result<()> {
        if let Some(snapshot) = self.snapshots.lock().await.get_mut(thread_id) {
            match &envelope.event {
                roder_api::events::RoderEvent::TurnCompleted(event) => {
                    if let Some(turn) = snapshot
                        .turns
                        .iter_mut()
                        .find(|turn| turn.turn_id == event.turn_id)
                    {
                        turn.completed_at = Some(event.timestamp);
                        turn.usage = event.usage.clone();
                    }
                }
                roder_api::events::RoderEvent::TranscriptItemAppended(event) => {
                    if let Some(item) = &event.item {
                        if let Some(turn) = snapshot
                            .turns
                            .iter_mut()
                            .find(|turn| turn.turn_id == event.turn_id)
                        {
                            turn.items.push(item.clone());
                        } else {
                            snapshot.turns.push(roder_api::thread::TurnRecord {
                                thread_id: thread_id.clone(),
                                turn_id: event.turn_id.clone(),
                                items: vec![item.clone()],
                                created_at: event.timestamp,
                                completed_at: None,
                                usage: None,
                                finish_reason: None,
                            });
                        }
                    }
                }
                _ => {}
            }
            snapshot.events.push(envelope.clone());
        }
        Ok(())
    }

    async fn append_item_event(
        &self,
        thread_id: &roder_api::events::ThreadId,
        item_event: &roder_api::thread::ThreadItemEvent,
    ) -> anyhow::Result<()> {
        if let Some(snapshot) = self.snapshots.lock().await.get_mut(thread_id) {
            snapshot.item_events.push(item_event.clone());
        }
        Ok(())
    }
}
