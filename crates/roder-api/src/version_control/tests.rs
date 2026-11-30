use super::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[test]
fn vcs_capability_states_round_trip_json() {
    let capabilities = VcsCapabilities {
        operations: vec![
            VcsOperationCapability::new(VcsOperation::Status, VcsCapabilityState::Supported),
            VcsOperationCapability::new(VcsOperation::Selection, VcsCapabilityState::Unsupported)
                .with_reason("hunk selection unavailable")
                .with_granularities(vec![VcsSelectionGranularity::Path]),
            VcsOperationCapability::new(VcsOperation::Restore, VcsCapabilityState::Partial),
            VcsOperationCapability::new(VcsOperation::SyncPush, VcsCapabilityState::ProviderNative)
                .with_provider_namespace("jj"),
        ],
    };

    let encoded = serde_json::to_value(&capabilities).expect("serialize capabilities");
    let decoded =
        serde_json::from_value::<VcsCapabilities>(encoded).expect("deserialize capabilities");

    assert_eq!(decoded, capabilities);
    assert_eq!(
        decoded
            .capability_for(VcsOperation::SyncPush)
            .unwrap()
            .state,
        VcsCapabilityState::ProviderNative
    );
}

#[test]
fn vcs_error_serializes_provider_operation_path_and_command_context() {
    let error = VcsError::CommandFailed {
        provider_id: "git".to_string(),
        operation: VcsOperation::ChangesRead,
        command: "git diff -- path".to_string(),
        exit_code: Some(128),
        stderr: "bad path".to_string(),
    };

    let encoded = serde_json::to_value(&error).expect("serialize vcs error");

    assert_eq!(encoded["providerId"], "git");
    assert_eq!(encoded["operation"], "changes_read");
    assert_eq!(encoded["command"], "git diff -- path");
    assert_eq!(encoded["exitCode"], 128);
    assert_eq!(encoded["stderr"], "bad path");
}

#[tokio::test]
async fn overlapping_detection_claims_resolve_by_priority_then_provider_id() {
    let workspace = PathBuf::from("/workspace");
    let resolver = RegistryVcsProviderResolver::new(vec![
        Arc::new(FakeProvider::new("zz-low", 1, &workspace)),
        Arc::new(FakeProvider::new("bb-high", 9, &workspace)),
        Arc::new(FakeProvider::new("aa-high", 9, &workspace)),
    ]);

    let resolution = resolver
        .resolve_provider(VcsResolveRequest {
            workspace_root: workspace,
            preferred_provider_id: None,
        })
        .await
        .expect("resolve provider");

    let VcsProviderResolution::Available { provider, claim } = resolution else {
        panic!("expected active provider");
    };
    assert_eq!(provider.id(), "aa-high");
    assert_eq!(claim.priority, 9);
}

#[tokio::test]
async fn preferred_provider_takes_precedence_over_claim_priority() {
    let workspace = PathBuf::from("/workspace");
    let resolver = RegistryVcsProviderResolver::new(vec![
        Arc::new(FakeProvider::new("git", 1, &workspace)),
        Arc::new(FakeProvider::new("jj", 9, &workspace)),
    ]);

    let resolution = resolver
        .resolve_provider(VcsResolveRequest {
            workspace_root: workspace,
            preferred_provider_id: Some("git".to_string()),
        })
        .await
        .expect("resolve provider");

    let VcsProviderResolution::Available { provider, .. } = resolution else {
        panic!("expected active provider");
    };
    assert_eq!(provider.id(), "git");
}

#[tokio::test]
async fn async_provider_trait_can_wrap_blocking_work_in_provider() {
    let provider = FakeProvider::new("blocking", 1, Path::new("/workspace"));

    let status = provider
        .status(VcsStatusRequest {
            workspace_root: PathBuf::from("/workspace"),
        })
        .await
        .expect("status");

    assert_eq!(status.provider.id, "blocking");
    assert_eq!(status.changed_file_count, 1);
}

#[tokio::test]
async fn unsupported_hunk_selection_reports_capability_error() {
    let provider = FakeProvider::new("fake", 1, Path::new("/workspace"));

    let error = provider
        .select(VcsSelectionRequest {
            workspace_root: PathBuf::from("/workspace"),
            paths: vec![PathBuf::from("src/lib.rs")],
            granularity: VcsSelectionGranularity::Hunk,
        })
        .await
        .expect_err("hunk selection should be unsupported");

    let VcsError::UnsupportedOperation {
        operation,
        capability,
        ..
    } = error
    else {
        panic!("expected unsupported operation");
    };
    assert_eq!(operation, VcsOperation::Selection);
    assert_eq!(
        capability.unwrap().granularities,
        vec![VcsSelectionGranularity::Hunk]
    );
}

struct FakeProvider {
    id: String,
    priority: i32,
    root: PathBuf,
}

impl FakeProvider {
    fn new(id: impl Into<String>, priority: i32, root: &Path) -> Self {
        Self {
            id: id.into(),
            priority,
            root: root.to_path_buf(),
        }
    }
}

#[async_trait::async_trait]
impl VcsProvider for FakeProvider {
    fn id(&self) -> VcsProviderId {
        self.id.clone()
    }

    fn display_name(&self) -> String {
        self.id.clone()
    }

    async fn detect(&self, _workspace_root: &Path) -> Result<Option<VcsDetectionClaim>, VcsError> {
        Ok(Some(VcsDetectionClaim {
            workspace: VcsWorkspace {
                root: self.root.clone(),
                id: None,
            },
            priority: self.priority,
            metadata: serde_json::Value::Null,
        }))
    }

    async fn status(&self, request: VcsStatusRequest) -> Result<VcsStatus, VcsError> {
        let id = self.id.clone();
        tokio::task::spawn_blocking(move || VcsStatus {
            provider: VcsProviderIdentity {
                id: id.clone(),
                display_name: id,
            },
            workspace: VcsWorkspace {
                root: request.workspace_root,
                id: None,
            },
            active_line: None,
            base: None,
            capabilities: VcsCapabilities {
                operations: vec![VcsOperationCapability::new(
                    VcsOperation::Status,
                    VcsCapabilityState::Supported,
                )],
            },
            changed_file_count: 1,
        })
        .await
        .map_err(|err| VcsError::Unavailable {
            operation: VcsOperation::Status,
            provider_id: Some(self.id.clone()),
            path: None,
            message: err.to_string(),
        })
    }

    async fn list_changes(
        &self,
        _request: VcsListChangesRequest,
    ) -> Result<Vec<VcsChangedFile>, VcsError> {
        Ok(Vec::new())
    }

    async fn read_changed_content(
        &self,
        request: VcsReadChangedContentRequest,
    ) -> Result<VcsChangedContentPage, VcsError> {
        Ok(VcsChangedContentPage {
            path: request.path,
            content: Some(String::new()),
            offset: request.offset,
            total_lines: 0,
            next_offset: None,
            binary: false,
        })
    }
}
