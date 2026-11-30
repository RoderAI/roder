use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::types::*;

#[async_trait::async_trait]
pub trait VcsProvider: Send + Sync + 'static {
    fn id(&self) -> VcsProviderId;
    fn display_name(&self) -> String;

    async fn detect(&self, workspace_root: &Path) -> Result<Option<VcsDetectionClaim>, VcsError>;
    async fn status(&self, request: VcsStatusRequest) -> Result<VcsStatus, VcsError>;
    async fn list_changes(
        &self,
        request: VcsListChangesRequest,
    ) -> Result<Vec<VcsChangedFile>, VcsError>;
    /// Enumerate every file under `workspace_root` that the provider tracks or
    /// treats as non-ignored. Providers that cannot enumerate the workspace
    /// return [`VcsError::UnsupportedOperation`] so callers can fall back to a
    /// plain filesystem walk. The default implementation is unsupported.
    async fn list_files(&self, request: VcsListFilesRequest) -> Result<VcsFileListing, VcsError> {
        let _ = request;
        Err(VcsError::UnsupportedOperation {
            provider_id: self.id(),
            operation: VcsOperation::FileList,
            capability: None,
            message: "file listing is not supported by this provider".to_string(),
        })
    }
    async fn status_with_changes(
        &self,
        request: VcsListChangesRequest,
    ) -> Result<VcsStatusWithChanges, VcsError> {
        let status = self
            .status(VcsStatusRequest {
                workspace_root: request.workspace_root.clone(),
            })
            .await?;
        let files = self.list_changes(request).await?;
        Ok(VcsStatusWithChanges { status, files })
    }
    async fn list_changes_against_base(
        &self,
        request: VcsListChangesRequest,
        _base: Option<VcsBase>,
    ) -> Result<Vec<VcsChangedFile>, VcsError> {
        self.list_changes(request).await
    }
    async fn read_changed_content(
        &self,
        request: VcsReadChangedContentRequest,
    ) -> Result<VcsChangedContentPage, VcsError>;

    async fn select(&self, request: VcsSelectionRequest) -> Result<VcsOperationResult, VcsError> {
        Err(unsupported(
            self.id(),
            VcsOperation::Selection,
            "selection is not supported by this provider",
            request.granularity,
        ))
    }

    async fn create_snapshot(
        &self,
        _request: VcsSnapshotCreateRequest,
    ) -> Result<VcsSnapshot, VcsError> {
        Err(unsupported(
            self.id(),
            VcsOperation::SnapshotCreate,
            "snapshot creation is not supported by this provider",
            VcsSelectionGranularity::None,
        ))
    }

    async fn restore(&self, _request: VcsRestoreRequest) -> Result<VcsOperationResult, VcsError> {
        Err(unsupported(
            self.id(),
            VcsOperation::Restore,
            "restore is not supported by this provider",
            VcsSelectionGranularity::None,
        ))
    }

    async fn list_lines(&self, workspace_root: PathBuf) -> Result<Vec<VcsLineOfWork>, VcsError> {
        Err(VcsError::UnsupportedOperation {
            provider_id: self.id(),
            operation: VcsOperation::LineList,
            capability: None,
            message: format!(
                "line listing is not supported for {}",
                workspace_root.display()
            ),
        })
    }

    async fn switch_line(
        &self,
        _request: VcsLineSwitchRequest,
    ) -> Result<VcsOperationResult, VcsError> {
        Err(VcsError::UnsupportedOperation {
            provider_id: self.id(),
            operation: VcsOperation::LineSwitch,
            capability: None,
            message: "line switching is not supported by this provider".to_string(),
        })
    }

    async fn sync(&self, request: VcsSyncRequest) -> Result<VcsOperationResult, VcsError> {
        let operation = match request.operation {
            VcsSyncOperation::Fetch => VcsOperation::SyncFetch,
            VcsSyncOperation::Pull => VcsOperation::SyncPull,
            VcsSyncOperation::Push => VcsOperation::SyncPush,
        };
        Err(VcsError::UnsupportedOperation {
            provider_id: self.id(),
            operation,
            capability: None,
            message: "sync is not supported by this provider".to_string(),
        })
    }
}

#[async_trait::async_trait]
pub trait VcsProviderResolver: Send + Sync + 'static {
    async fn resolve_provider(
        &self,
        request: VcsResolveRequest,
    ) -> Result<VcsProviderResolution, VcsError>;
}

#[derive(Clone, Default)]
pub struct RegistryVcsProviderResolver {
    providers: Vec<Arc<dyn VcsProvider>>,
}

impl RegistryVcsProviderResolver {
    pub fn new(providers: Vec<Arc<dyn VcsProvider>>) -> Self {
        Self { providers }
    }
}

#[async_trait::async_trait]
impl VcsProviderResolver for RegistryVcsProviderResolver {
    async fn resolve_provider(
        &self,
        request: VcsResolveRequest,
    ) -> Result<VcsProviderResolution, VcsError> {
        if let Some(preferred) = request.preferred_provider_id {
            for provider in &self.providers {
                if provider.id() == preferred {
                    return match provider.detect(&request.workspace_root).await? {
                        Some(claim) => Ok(VcsProviderResolution::Available {
                            provider: Arc::clone(provider),
                            claim,
                        }),
                        None => Ok(VcsProviderResolution::Unavailable {
                            workspace_root: request.workspace_root,
                        }),
                    };
                }
            }
            return Ok(VcsProviderResolution::Unavailable {
                workspace_root: request.workspace_root,
            });
        }

        let mut claims = Vec::new();
        for provider in &self.providers {
            if let Some(claim) = provider.detect(&request.workspace_root).await? {
                claims.push((Arc::clone(provider), claim));
            }
        }
        claims.sort_by(
            |(left_provider, left_claim), (right_provider, right_claim)| {
                right_claim
                    .priority
                    .cmp(&left_claim.priority)
                    .then_with(|| {
                        right_claim
                            .workspace
                            .root
                            .components()
                            .count()
                            .cmp(&left_claim.workspace.root.components().count())
                    })
                    .then_with(|| left_provider.id().cmp(&right_provider.id()))
            },
        );
        if let Some((provider, claim)) = claims.into_iter().next() {
            Ok(VcsProviderResolution::Available { provider, claim })
        } else {
            Ok(VcsProviderResolution::Unavailable {
                workspace_root: request.workspace_root,
            })
        }
    }
}

fn unsupported(
    provider_id: VcsProviderId,
    operation: VcsOperation,
    message: impl Into<String>,
    granularity: VcsSelectionGranularity,
) -> VcsError {
    VcsError::UnsupportedOperation {
        provider_id,
        operation,
        capability: Some(
            VcsOperationCapability::new(operation, VcsCapabilityState::Unsupported)
                .with_granularities(vec![granularity]),
        ),
        message: message.into(),
    }
}
