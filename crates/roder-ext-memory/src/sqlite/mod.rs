use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use roder_api::embeddings::EmbeddingProvider;
use roder_api::extension::MemoryStoreId;
use roder_api::memory::{
    MemoryId, MemoryQuery, MemoryRecord, MemoryScope, MemorySearchResult, MemoryStore,
    MemoryStoreFactory,
};
use rusqlite::{Connection, params};
use time::OffsetDateTime;

use crate::embed::{FALLBACK_PROVIDER, MemoryEmbedder, MemoryEmbedding};
use crate::schema;
use crate::vector;

mod queries;
#[cfg(test)]
mod tests;

pub use queries::content_hash;
use queries::{ensure_scope, format_time, list_records, load_record, search_records};

pub struct SqliteMemoryStoreFactory {
    base_path: PathBuf,
    embedding_provider: Option<Arc<dyn EmbeddingProvider>>,
}

impl SqliteMemoryStoreFactory {
    pub fn new(base_path: PathBuf) -> Self {
        Self {
            base_path,
            embedding_provider: None,
        }
    }

    pub fn with_embedding_provider(
        mut self,
        embedding_provider: Option<Arc<dyn EmbeddingProvider>>,
    ) -> Self {
        self.embedding_provider = embedding_provider;
        self
    }
}

impl MemoryStoreFactory for SqliteMemoryStoreFactory {
    fn id(&self) -> MemoryStoreId {
        "sqlite-memory".to_string()
    }

    fn create(&self) -> Arc<dyn MemoryStore> {
        Arc::new(
            SqliteMemoryStore::open_with_embedding_provider(
                self.base_path.join("memories.sqlite3"),
                self.embedding_provider.clone(),
            )
            .unwrap(),
        )
    }
}

pub struct SqliteMemoryStore {
    path: PathBuf,
    conn: Mutex<Connection>,
    embedder: MemoryEmbedder,
}

impl SqliteMemoryStore {
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        Self::open_with_embedding_provider(path, None)
    }

    pub fn open_with_embedding_provider(
        path: PathBuf,
        embedding_provider: Option<Arc<dyn EmbeddingProvider>>,
    ) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path).with_context(|| format!("open {}", path.display()))?;
        schema::migrate(&conn)?;
        let store = Self {
            path,
            conn: Mutex::new(conn),
            embedder: MemoryEmbedder::new(embedding_provider),
        };
        store.import_jsonl_once()?;
        Ok(store)
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub(super) fn with_conn<T>(
        &self,
        f: impl FnOnce(&Connection) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow::anyhow!("memory sqlite connection lock poisoned"))?;
        f(&conn)
    }

    fn import_jsonl_once(&self) -> anyhow::Result<()> {
        let Some(dir) = self.path.parent() else {
            return Ok(());
        };
        let jsonl = dir.join("memories.jsonl");
        let marker = dir.join(".memories-jsonl-imported");
        if !jsonl.exists() || marker.exists() {
            return Ok(());
        }
        let contents = std::fs::read_to_string(&jsonl)?;
        for line in contents.lines().filter(|line| !line.trim().is_empty()) {
            let record: MemoryRecord = serde_json::from_str(line)?;
            let embedding = MemoryEmbedder::fallback_embedding(&record.text);
            self.put_blocking(record, embedding)?;
        }
        std::fs::write(marker, b"imported\n")?;
        Ok(())
    }

    fn put_blocking(
        &self,
        mut record: MemoryRecord,
        embedding: MemoryEmbedding,
    ) -> anyhow::Result<MemoryId> {
        self.with_conn(|conn| {
            let now = OffsetDateTime::now_utc();
            let id = record
                .id
                .clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let hash = record
                .content_hash
                .clone()
                .unwrap_or_else(|| content_hash(&record.text));
            let scope_id = ensure_scope(conn, &record.scope)?;
            let metadata = serde_json::to_string(&record.metadata)?;
            conn.execute(
                "INSERT INTO memories(id, scope_id, text, content_hash, metadata, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)
                 ON CONFLICT(id) DO UPDATE SET text = excluded.text, content_hash = excluded.content_hash,
                   metadata = excluded.metadata, updated_at = excluded.updated_at, deleted_at = NULL",
                params![
                    id,
                    scope_id,
                    record.text,
                    hash,
                    metadata,
                    format_time(record.created_at),
                    format_time(now),
                ],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO memory_embeddings(memory_id, provider_id, model, dimensions, embedding, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    embedding.provider_id,
                    embedding.model,
                    embedding.values.len() as i64,
                    vector::encode(&embedding.values),
                    format_time(now),
                ],
            )?;
            record.id = Some(id.clone());
            Ok(id)
        })
    }

    async fn query_embedding(&self, query: &MemoryQuery) -> Option<MemoryEmbedding> {
        if query.text.trim().is_empty() {
            return None;
        }
        if let Some(provider_id) = query.provider_id.as_deref() {
            if provider_id == FALLBACK_PROVIDER {
                return Some(MemoryEmbedder::fallback_embedding(&query.text));
            }
            if !self.embedder.can_embed_provider(provider_id) {
                return None;
            }
        }
        Some(
            self.embedder
                .embed_query(&query.text, query.model.as_deref())
                .await,
        )
    }
}

#[async_trait::async_trait]
impl MemoryStore for SqliteMemoryStore {
    fn id(&self) -> MemoryStoreId {
        "sqlite-memory".to_string()
    }

    async fn put(&self, record: MemoryRecord) -> anyhow::Result<MemoryId> {
        let embedding = self.embedder.embed_document(&record.text, None).await;
        self.put_blocking(record, embedding)
    }

    async fn get(&self, id: &MemoryId) -> anyhow::Result<Option<MemoryRecord>> {
        self.with_conn(|conn| load_record(conn, id))
    }

    async fn search(&self, query: MemoryQuery) -> anyhow::Result<Vec<MemorySearchResult>> {
        let query_embedding = self.query_embedding(&query).await;
        self.with_conn(|conn| search_records(conn, query, query_embedding.as_ref()))
    }

    async fn delete(&self, id: &MemoryId) -> anyhow::Result<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE memories SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![format_time(OffsetDateTime::now_utc()), id],
            )?;
            Ok(())
        })
    }

    async fn list(
        &self,
        scope: Option<MemoryScope>,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        self.with_conn(|conn| list_records(conn, scope, limit))
    }
}
