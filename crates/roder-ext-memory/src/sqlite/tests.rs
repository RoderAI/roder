use std::sync::Arc;

use roder_api::embeddings::{
    EmbeddingModelDescriptor, EmbeddingProvider, EmbeddingProviderDescriptor, EmbeddingRequest,
    EmbeddingResponse, EmbeddingVector,
};
use roder_api::memory::{MemoryQuery, MemoryRecord, MemoryScope, MemoryStore};
use rusqlite::params;
use time::OffsetDateTime;

use super::SqliteMemoryStore;

fn record(text: &str, scope: MemoryScope) -> MemoryRecord {
    MemoryRecord {
        id: None,
        scope,
        text: text.to_string(),
        content_hash: None,
        metadata: serde_json::json!({}),
        usage: None,
        deleted: false,
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    }
}

#[derive(Clone)]
struct TestEmbeddingProvider;

#[async_trait::async_trait]
impl EmbeddingProvider for TestEmbeddingProvider {
    fn descriptor(&self) -> EmbeddingProviderDescriptor {
        EmbeddingProviderDescriptor {
            id: "test".to_string(),
            name: "Test Embeddings".to_string(),
            default_model: "test-model".to_string(),
            models: vec![EmbeddingModelDescriptor {
                id: "test-model".to_string(),
                dimensions: 3,
                default: true,
            }],
        }
    }

    async fn embed(&self, request: EmbeddingRequest) -> anyhow::Result<EmbeddingResponse> {
        let embeddings = request
            .inputs
            .into_iter()
            .enumerate()
            .map(|(index, input)| EmbeddingVector {
                index,
                values: if input.contains("needle") {
                    vec![1.0, 0.0, 0.0]
                } else {
                    vec![0.0, 1.0, 0.0]
                },
            })
            .collect();
        Ok(EmbeddingResponse {
            provider_id: "test".to_string(),
            model: request.model,
            embeddings,
        })
    }
}

#[tokio::test]
async fn sqlite_store_persists_and_searches_project_memory() {
    let path = std::env::temp_dir().join(format!("roder-memory-{}.sqlite3", uuid::Uuid::new_v4()));
    let store = SqliteMemoryStore::open(path).unwrap();
    let id = store
        .put(record(
            "sqlite vector memory",
            MemoryScope::Project("p".to_string()),
        ))
        .await
        .unwrap();
    assert!(store.get(&id).await.unwrap().is_some());
    let results = store
        .search(MemoryQuery {
            scope: Some(MemoryScope::Project("p".to_string())),
            text: "sqlite memory".to_string(),
            limit: 5,
            include_global: false,
            provider_id: None,
            model: None,
        })
        .await
        .unwrap();
    assert_eq!(results[0].record.id.as_deref(), Some(id.as_str()));
}

#[tokio::test]
async fn sqlite_store_uses_configured_embedding_provider() {
    let path = std::env::temp_dir().join(format!(
        "roder-memory-provider-{}.sqlite3",
        uuid::Uuid::new_v4()
    ));
    let store = SqliteMemoryStore::open_with_embedding_provider(
        path,
        Some(Arc::new(TestEmbeddingProvider)),
    )
    .unwrap();
    let wanted = store
        .put(record(
            "needle vector memory",
            MemoryScope::Project("p".to_string()),
        ))
        .await
        .unwrap();
    store
        .put(record(
            "billing policy",
            MemoryScope::Project("p".to_string()),
        ))
        .await
        .unwrap();

    let row = store
        .with_conn(|conn| {
            conn.query_row(
                "SELECT provider_id, model, dimensions FROM memory_embeddings WHERE memory_id = ?1",
                params![&wanted],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(row, ("test".to_string(), "test-model".to_string(), 3));

    let results = store
        .search(MemoryQuery {
            scope: Some(MemoryScope::Project("p".to_string())),
            text: "needle".to_string(),
            limit: 5,
            include_global: false,
            provider_id: None,
            model: None,
        })
        .await
        .unwrap();
    assert_eq!(results[0].record.id.as_deref(), Some(wanted.as_str()));
}
