use std::collections::HashSet;
use std::sync::Arc;

use anyhow::bail;
use roder_api::extension::MemoryStoreId;
use roder_api::memory::{
    MemoryId, MemoryQuery, MemoryRecord, MemoryScope, MemorySearchResult, MemoryStore,
    MemoryStoreFactory,
};
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::HonchoMemoryConfig;
use crate::client::{HonchoClient, HonchoMessage};

mod codec;
pub use codec::compose_id;
use codec::{
    format_time, live_filters, merge_metadata, message_metadata, metadata_flag,
    record_from_message, records_from_messages, sanitize_id, search_result, split_id,
};

pub const STORE_ID: &str = "honcho-memory";

/// Derived session ids are prefixed so memory sessions are recognizable next
/// to whatever other sessions live in the Honcho workspace.
const SESSION_PREFIX: &str = "roder-memory-";
/// Bound on `roder_superseded_by` chain walks; each memory update adds one
/// hop, so this caps how many historical updates `get` will traverse.
const MAX_SUPERSEDE_HOPS: usize = 16;

pub struct HonchoMemoryStoreFactory {
    config: HonchoMemoryConfig,
}

impl HonchoMemoryStoreFactory {
    pub fn new(config: HonchoMemoryConfig) -> Self {
        Self { config }
    }
}

impl MemoryStoreFactory for HonchoMemoryStoreFactory {
    fn id(&self) -> MemoryStoreId {
        STORE_ID.to_string()
    }

    fn create(&self) -> Arc<dyn MemoryStore> {
        Arc::new(HonchoMemoryStore::new(self.config.clone()))
    }
}

pub struct HonchoMemoryStore {
    config: HonchoMemoryConfig,
    client: HonchoClient,
    base_ready: tokio::sync::OnceCell<()>,
    ready_sessions: tokio::sync::Mutex<HashSet<String>>,
}

impl HonchoMemoryStore {
    pub fn new(config: HonchoMemoryConfig) -> Self {
        let client = HonchoClient::new(&config);
        Self {
            config,
            client,
            base_ready: tokio::sync::OnceCell::new(),
            ready_sessions: tokio::sync::Mutex::new(HashSet::new()),
        }
    }

    pub fn session_id_for_scope(&self, scope: &MemoryScope) -> String {
        match &self.config.session_id {
            Some(pinned) => pinned.clone(),
            None => format!("{SESSION_PREFIX}{}", sanitize_id(&scope.stable_id())),
        }
    }

    async fn ensure_base(&self) -> anyhow::Result<()> {
        self.base_ready
            .get_or_try_init(|| async {
                self.client
                    .ensure_workspace(&self.config.workspace_id)
                    .await?;
                self.client
                    .ensure_peer(&self.config.workspace_id, &self.config.peer_id)
                    .await?;
                Ok::<(), anyhow::Error>(())
            })
            .await?;
        Ok(())
    }

    async fn ensure_session(&self, session: &str) -> anyhow::Result<()> {
        self.ensure_base().await?;
        let mut ready = self.ready_sessions.lock().await;
        if ready.contains(session) {
            return Ok(());
        }
        self.client
            .ensure_session(
                &self.config.workspace_id,
                session,
                &self.config.peer_id,
                json!({ "roder_memory": true }),
            )
            .await?;
        ready.insert(session.to_string());
        Ok(())
    }

    async fn create(&self, record: MemoryRecord) -> anyhow::Result<MemoryId> {
        let session = self.session_id_for_scope(&record.scope);
        self.ensure_session(&session).await?;
        let metadata = message_metadata(&record);
        let message = self
            .client
            .add_message(
                &self.config.workspace_id,
                &session,
                &self.config.peer_id,
                &record.text,
                metadata,
                &format_time(record.created_at),
            )
            .await?;
        Ok(compose_id(&session, &message.id))
    }

    /// Honcho message content is immutable, so an update writes a fresh
    /// message and tombstones the old one with a `roder_superseded_by`
    /// pointer; `get`/`delete` follow the pointer chain to the live head.
    async fn update_existing(
        &self,
        id: MemoryId,
        record: MemoryRecord,
    ) -> anyhow::Result<MemoryId> {
        let Some((session, message)) = self.resolve_head(&id).await? else {
            bail!("memory not found: {id}");
        };
        let new_id = self.create(MemoryRecord { id: None, ..record }).await?;
        let mut metadata = message.metadata.clone();
        merge_metadata(
            &mut metadata,
            json!({
                "roder_deleted": true,
                "roder_superseded_by": new_id,
                "roder_updated_at": format_time(OffsetDateTime::now_utc()),
            }),
        );
        self.client
            .update_message_metadata(&self.config.workspace_id, &session, &message.id, metadata)
            .await?;
        Ok(new_id)
    }

    /// Follows the supersede chain starting at `id` and returns the final
    /// message (live head, or a plain tombstone if the memory was deleted).
    async fn resolve_chain(&self, id: &str) -> anyhow::Result<Option<(String, HonchoMessage)>> {
        let Some((mut session, mut message_id)) = split_id(id) else {
            return Ok(None);
        };
        for _ in 0..MAX_SUPERSEDE_HOPS {
            let Some(message) = self
                .client
                .get_message(&self.config.workspace_id, &session, &message_id)
                .await?
            else {
                return Ok(None);
            };
            if message.peer_id != self.config.peer_id {
                return Ok(None);
            }
            let superseded_by = message
                .metadata
                .get("roder_superseded_by")
                .and_then(Value::as_str)
                .map(str::to_string);
            let deleted = metadata_flag(&message.metadata, "roder_deleted");
            match superseded_by {
                Some(next) if deleted => {
                    let Some((next_session, next_message)) = split_id(&next) else {
                        return Ok(Some((session, message)));
                    };
                    session = next_session;
                    message_id = next_message;
                }
                _ => return Ok(Some((session, message))),
            }
        }
        bail!("memory supersede chain exceeded {MAX_SUPERSEDE_HOPS} hops for {id}");
    }

    /// Like `resolve_chain` but only returns live (non-deleted) heads.
    async fn resolve_head(&self, id: &str) -> anyhow::Result<Option<(String, HonchoMessage)>> {
        let Some((session, message)) = self.resolve_chain(id).await? else {
            return Ok(None);
        };
        if metadata_flag(&message.metadata, "roder_deleted") {
            return Ok(None);
        }
        Ok(Some((session, message)))
    }

    async fn list_records(
        &self,
        scope: Option<&MemoryScope>,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        self.ensure_base().await?;
        let size = limit.clamp(1, 100);
        let mut records = Vec::new();
        match scope {
            Some(scope) => {
                let session = self.session_id_for_scope(scope);
                let filters = live_filters(&self.config.peer_id, Some(&scope.stable_id()));
                let messages = self
                    .client
                    .list_session_messages(&self.config.workspace_id, &session, filters, size)
                    .await?;
                records.extend(records_from_messages(
                    messages,
                    &self.config.peer_id,
                    Some(scope),
                ));
            }
            None => {
                let sessions = match &self.config.session_id {
                    Some(pinned) => vec![pinned.clone()],
                    None => {
                        self.client
                            .list_sessions(
                                &self.config.workspace_id,
                                json!({ "metadata": { "roder_memory": true } }),
                                100,
                            )
                            .await?
                    }
                };
                for session in sessions {
                    if records.len() >= size {
                        break;
                    }
                    let messages = self
                        .client
                        .list_session_messages(
                            &self.config.workspace_id,
                            &session,
                            live_filters(&self.config.peer_id, None),
                            size,
                        )
                        .await?;
                    records.extend(records_from_messages(messages, &self.config.peer_id, None));
                }
            }
        }
        records.sort_by_key(|record| std::cmp::Reverse(record.updated_at));
        records.truncate(size);
        Ok(records)
    }
}

#[async_trait::async_trait]
impl MemoryStore for HonchoMemoryStore {
    fn id(&self) -> MemoryStoreId {
        STORE_ID.to_string()
    }

    async fn put(&self, record: MemoryRecord) -> anyhow::Result<MemoryId> {
        match record.id.clone() {
            Some(id) => self.update_existing(id, record).await,
            None => self.create(record).await,
        }
    }

    async fn get(&self, id: &MemoryId) -> anyhow::Result<Option<MemoryRecord>> {
        let Some((session, message)) = self.resolve_chain(id).await? else {
            return Ok(None);
        };
        Ok(record_from_message(&message, &session))
    }

    async fn search(&self, query: MemoryQuery) -> anyhow::Result<Vec<MemorySearchResult>> {
        let limit = query.limit.max(1);
        if query.text.trim().is_empty() {
            let mut records = self.list_records(query.scope.as_ref(), limit).await?;
            if query.include_global
                && query.scope.as_ref() != Some(&MemoryScope::Global)
                && query.scope.is_some()
            {
                records.extend(self.list_records(Some(&MemoryScope::Global), limit).await?);
                records.sort_by_key(|record| std::cmp::Reverse(record.updated_at));
            }
            records.truncate(limit);
            return Ok(records
                .into_iter()
                .map(|record| search_result(record, 1.0))
                .collect());
        }

        self.ensure_base().await?;
        let mut scope_ids: Vec<Option<String>> = match &query.scope {
            Some(scope) => {
                let mut ids = vec![Some(scope.stable_id())];
                if query.include_global && *scope != MemoryScope::Global {
                    ids.push(Some(MemoryScope::Global.stable_id()));
                }
                ids
            }
            None => vec![None],
        };
        let mut results = Vec::new();
        for scope_id in scope_ids.drain(..) {
            let filters = live_filters(&self.config.peer_id, scope_id.as_deref());
            let messages = self
                .client
                .search_workspace(&self.config.workspace_id, &query.text, filters, limit)
                .await?;
            for (rank, message) in messages.iter().enumerate() {
                if message.peer_id != self.config.peer_id {
                    continue;
                }
                let Some(record) = record_from_message(message, &message.session_id) else {
                    continue;
                };
                if record.deleted {
                    continue;
                }
                if let Some(scope_id) = scope_id.as_deref()
                    && record.scope.stable_id() != scope_id
                {
                    continue;
                }
                results.push(search_result(record, 1.0 / (1.0 + rank as f32)));
            }
        }
        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        results.truncate(limit);
        Ok(results)
    }

    async fn delete(&self, id: &MemoryId) -> anyhow::Result<()> {
        let Some((session, message)) = self.resolve_head(id).await? else {
            return Ok(());
        };
        let mut metadata = message.metadata.clone();
        merge_metadata(
            &mut metadata,
            json!({
                "roder_deleted": true,
                "roder_updated_at": format_time(OffsetDateTime::now_utc()),
            }),
        );
        self.client
            .update_message_metadata(&self.config.workspace_id, &session, &message.id, metadata)
            .await?;
        Ok(())
    }

    async fn list(
        &self,
        scope: Option<MemoryScope>,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        self.list_records(scope.as_ref(), limit).await
    }
}
