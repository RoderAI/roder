use std::sync::Arc;

use roder_api::events::RoderEvent;
use roder_api::media::{MediaArtifact, MediaAttachment, data_url};
use roder_api::memory::{MemoryProviderSelection, MemoryQuery, MemoryRecord};
use roder_core::media_artifacts::MediaArtifactStore;
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params, not_found};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("media/list", |s, p| Box::pin(s.handle_media_list(p)))
        .typed("media/read", |s, p| Box::pin(s.handle_media_read(p)))
        .typed("media/thumbnail", |s, p| {
            Box::pin(s.handle_media_thumbnail(p))
        })
        .typed("media/delete", |s, p| Box::pin(s.handle_media_delete(p)))
        .typed("media/attachToTurn", |s, p| {
            Box::pin(s.handle_media_attach_to_turn(p))
        })
        .no_params("media/image/providers/list", |s| {
            Box::pin(s.handle_media_image_providers_list())
        })
        .typed("media/image/generate", |s, p| {
            Box::pin(s.handle_media_image_generate(p))
        })
        .typed("artifact/list", |s, p| Box::pin(s.handle_artifact_list(p)))
        .typed("artifact/read", |s, p| Box::pin(s.handle_artifact_read(p)))
        .typed("artifact/grep", |s, p| Box::pin(s.handle_artifact_grep(p)))
        .typed("artifact/tail", |s, p| Box::pin(s.handle_artifact_tail(p)))
        .typed("artifact/delete", |s, p| {
            Box::pin(s.handle_artifact_delete(p))
        })
        .typed("memory/list", |s, p| Box::pin(s.handle_memory_list(p)))
        .typed("memory/read", |s, p| Box::pin(s.handle_memory_read(p)))
        .typed("memory/save", |s, p| Box::pin(s.handle_memory_save(p)))
        .typed("memory/update", |s, p| Box::pin(s.handle_memory_update(p)))
        .typed("memory/delete", |s, p| Box::pin(s.handle_memory_delete(p)))
        .typed("memory/query", |s, p| Box::pin(s.handle_memory_query(p)))
        .no_params("memory/provider/list", |s| {
            Box::pin(s.handle_memory_provider_list())
        })
        .typed("memory/provider/set", |s, p| {
            Box::pin(s.handle_memory_provider_set(p))
        })
        .typed("memory/recall/preview", |s, p| {
            Box::pin(s.handle_memory_recall_preview(p))
        });
}

impl AppServer {
    async fn handle_media_list(
        &self,
        params: MediaListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let mut artifacts = self.media_store()?.list().map_err(internal_error)?;
        if let Some(kind) = params.kind {
            artifacts.retain(|artifact| artifact.kind == kind);
        }
        Ok(serde_json::to_value(MediaListResult { artifacts }).unwrap())
    }

    async fn handle_media_read(
        &self,
        params: MediaReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (artifact, bytes) = self
            .media_store()?
            .read(&params.artifact_id, params.max_bytes)
            .map_err(internal_error)?;
        Ok(serde_json::to_value(MediaReadResult {
            artifact,
            bytes_base64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes),
        })
        .unwrap())
    }

    async fn handle_media_thumbnail(
        &self,
        params: MediaThumbnailParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let preview = self
            .media_store()?
            .preview(&params.artifact_id)
            .map_err(internal_error)?;
        Ok(serde_json::to_value(MediaThumbnailResult { preview }).unwrap())
    }

    async fn handle_media_delete(
        &self,
        params: MediaDeleteParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let deleted = self
            .media_store()?
            .delete(&params.artifact_id)
            .map_err(internal_error)?;
        if deleted {
            self.runtime
                .emit(RoderEvent::MediaArtifactDeleted(
                    roder_api::events::MediaArtifactDeleted {
                        artifact_id: params.artifact_id,
                        timestamp: time::OffsetDateTime::now_utc(),
                    },
                ))
                .await;
        }
        Ok(serde_json::to_value(MediaDeleteResult { deleted }).unwrap())
    }

    async fn handle_media_attach_to_turn(
        &self,
        params: MediaAttachToTurnParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (artifact, bytes) = self
            .media_store()?
            .read(&params.artifact_id, None)
            .map_err(internal_error)?;
        let bytes_base64 =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
        let attachment = MediaAttachment {
            artifact_id: artifact.id.clone(),
            mime_type: artifact.mime_type.clone(),
            data_url: data_url(&artifact.mime_type, &bytes_base64),
        };
        let image = artifact_is_image(&artifact).then(|| roder_api::transcript::InputImage {
            image_url: attachment.data_url.clone(),
        });
        Ok(serde_json::to_value(MediaAttachToTurnResult { attachment, image }).unwrap())
    }

    /// Media methods share the runtime media-generation store so direct
    /// generations, tool generations, and `media/*` reads agree on one root.
    fn media_store(&self) -> Result<MediaArtifactStore, JsonRpcError> {
        self.runtime
            .media_generation()
            .store()
            .map_err(internal_error)
    }

    async fn handle_memory_list(
        &self,
        params: MemoryListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let memories = self
            .memory_store()?
            .list(params.scope, params.limit.unwrap_or(50))
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(MemoryListResult { memories }).unwrap())
    }

    async fn handle_memory_read(
        &self,
        params: MemoryReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let memory = self
            .memory_store()?
            .get(&params.memory_id)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(MemoryReadResult { memory }).unwrap())
    }

    async fn handle_memory_save(
        &self,
        params: MemorySaveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let now = time::OffsetDateTime::now_utc();
        let record = MemoryRecord {
            id: None,
            scope: params.scope,
            text: params.text,
            content_hash: None,
            metadata: params.metadata,
            usage: None,
            deleted: false,
            created_at: now,
            updated_at: now,
        };
        let store = self.memory_store()?;
        let memory_id = store.put(record).await.map_err(internal_error)?;
        if let Some(memory) = store.get(&memory_id).await.map_err(internal_error)? {
            self.runtime
                .emit(RoderEvent::MemorySaved(roder_api::events::MemorySaved {
                    memory,
                    timestamp: time::OffsetDateTime::now_utc(),
                }))
                .await;
        }
        Ok(serde_json::to_value(MemorySaveResult { memory_id }).unwrap())
    }

    async fn handle_memory_update(
        &self,
        params: MemoryUpdateParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let store = self.memory_store()?;
        let existing = store
            .get(&params.memory_id)
            .await
            .map_err(internal_error)?
            .ok_or_else(|| not_found(format!("unknown memory {:?}", params.memory_id)))?;
        let record = MemoryRecord {
            id: Some(params.memory_id.clone()),
            scope: existing.scope,
            text: params.text,
            content_hash: None,
            metadata: params.metadata,
            usage: existing.usage,
            deleted: false,
            created_at: existing.created_at,
            updated_at: time::OffsetDateTime::now_utc(),
        };
        let memory_id = store.put(record).await.map_err(internal_error)?;
        if let Some(memory) = store.get(&memory_id).await.map_err(internal_error)? {
            self.runtime
                .emit(RoderEvent::MemoryUpdated(
                    roder_api::events::MemoryUpdated {
                        memory,
                        timestamp: time::OffsetDateTime::now_utc(),
                    },
                ))
                .await;
        }
        Ok(serde_json::to_value(MemorySaveResult { memory_id }).unwrap())
    }

    async fn handle_memory_delete(
        &self,
        params: MemoryDeleteParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let existed = self
            .memory_store()?
            .get(&params.memory_id)
            .await
            .map_err(internal_error)?
            .is_some();
        if existed {
            self.memory_store()?
                .delete(&params.memory_id)
                .await
                .map_err(internal_error)?;
            self.runtime
                .emit(RoderEvent::MemoryDeleted(
                    roder_api::events::MemoryDeleted {
                        memory_id: params.memory_id.clone(),
                        timestamp: time::OffsetDateTime::now_utc(),
                    },
                ))
                .await;
        }
        Ok(serde_json::to_value(MemoryDeleteResult { deleted: existed }).unwrap())
    }

    async fn handle_memory_query(
        &self,
        params: MemoryQueryParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let selected_provider = selected_memory_provider();
        let results = self
            .memory_store()?
            .search(MemoryQuery {
                scope: params.scope.clone(),
                text: params.text.clone(),
                limit: params.limit.unwrap_or(10),
                include_global: params.include_global,
                provider_id: Some(selected_provider.provider_id),
                model: Some(selected_provider.model),
            })
            .await
            .map_err(internal_error)?;
        self.runtime
            .emit(RoderEvent::MemoryQueried(
                roder_api::events::MemoryQueried {
                    scope: params.scope,
                    query: params.text,
                    result_count: results.len(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(MemoryQueryResult { results }).unwrap())
    }

    async fn handle_memory_provider_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        let providers = self
            .runtime
            .registry()
            .embedding_providers
            .iter()
            .map(|provider| provider.descriptor())
            .collect::<Vec<_>>();
        Ok(serde_json::to_value(MemoryProviderListResult {
            providers,
            selected: selected_memory_provider(),
        })
        .unwrap())
    }

    async fn handle_memory_provider_set(
        &self,
        params: MemoryProviderSetParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let descriptor = self
            .runtime
            .registry()
            .embedding_providers
            .iter()
            .map(|provider| provider.descriptor())
            .find(|descriptor| descriptor.id == params.provider_id)
            .ok_or_else(|| {
                invalid_params(format!(
                    "unknown memory embedding provider {:?}",
                    params.provider_id
                ))
            })?;
        if !descriptor
            .models
            .iter()
            .any(|model| model.id == params.model)
        {
            return Err(invalid_params(format!(
                "unknown model {:?} for memory embedding provider {:?}",
                params.model, params.provider_id
            )));
        }
        let selected = MemoryProviderSelection {
            provider_id: params.provider_id,
            model: params.model,
        };
        roder_config::save_memory_embedding_provider(&selected.provider_id, &selected.model)
            .map_err(internal_error)?;
        self.runtime
            .emit(RoderEvent::MemoryProviderChanged(
                roder_api::events::MemoryProviderChanged {
                    provider: selected.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(selected).unwrap())
    }

    async fn handle_memory_recall_preview(
        &self,
        params: MemoryRecallPreviewParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let selected_provider = selected_memory_provider();
        let results = self
            .memory_store()?
            .search(MemoryQuery {
                scope: params.scope,
                text: params.text,
                limit: params.limit.unwrap_or(5),
                include_global: params.include_global,
                provider_id: Some(selected_provider.provider_id),
                model: Some(selected_provider.model),
            })
            .await
            .map_err(internal_error)?;
        let citations = results
            .iter()
            .filter_map(|result| result.citation.clone())
            .collect::<Vec<_>>();
        self.runtime
            .emit(RoderEvent::MemoryRecallReady(
                roder_api::events::MemoryRecallReady {
                    thread_id: params.thread_id,
                    turn_id: params.turn_id,
                    citations: citations.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(MemoryRecallPreviewResult { citations, results }).unwrap())
    }

    fn memory_store(&self) -> Result<Arc<dyn roder_api::memory::MemoryStore>, JsonRpcError> {
        self.runtime
            .registry()
            .memory_stores
            .first()
            .map(|factory| factory.create())
            .ok_or_else(|| JsonRpcError {
                code: -32000,
                message: "No memory store is registered".to_string(),
                data: None,
            })
    }
}

fn artifact_is_image(artifact: &MediaArtifact) -> bool {
    matches!(artifact.kind, roder_api::media::MediaKind::Image)
        && artifact.mime_type.starts_with("image/")
}

fn selected_memory_provider() -> MemoryProviderSelection {
    let memories = roder_config::load_config()
        .unwrap_or_default()
        .memories
        .unwrap_or_default();
    MemoryProviderSelection {
        provider_id: memories
            .embedding_provider
            .unwrap_or_else(|| "openai".to_string()),
        model: memories
            .embedding_model
            .unwrap_or_else(|| "text-embedding-3-large".to_string()),
    }
}
