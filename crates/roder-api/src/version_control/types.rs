use super::provider::VcsProvider;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub type VcsProviderId = String;
pub type VcsWorkspaceId = String;
pub type VcsLineId = String;
pub type VcsSnapshotId = String;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsProviderIdentity {
    pub id: VcsProviderId,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsWorkspace {
    pub root: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<VcsWorkspaceId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsLineOfWork {
    pub id: VcsLineId,
    pub name: String,
    pub kind: VcsLineKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsLineKind {
    Branch,
    Bookmark,
    WorkingCopy,
    Revision,
    ProviderNative,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsBase {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsStatus {
    pub provider: VcsProviderIdentity,
    pub workspace: VcsWorkspace,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_line: Option<VcsLineOfWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<VcsBase>,
    pub capabilities: VcsCapabilities,
    #[serde(default)]
    pub changed_file_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsStatusWithChanges {
    pub status: VcsStatus,
    pub files: Vec<VcsChangedFile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsCapabilities {
    #[serde(default)]
    pub operations: Vec<VcsOperationCapability>,
}

impl VcsCapabilities {
    pub fn capability_for(&self, operation: VcsOperation) -> Option<&VcsOperationCapability> {
        self.operations
            .iter()
            .find(|capability| capability.operation == operation)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsOperationCapability {
    pub operation: VcsOperation,
    pub state: VcsCapabilityState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granularities: Vec<VcsSelectionGranularity>,
}

impl VcsOperationCapability {
    pub fn new(operation: VcsOperation, state: VcsCapabilityState) -> Self {
        Self {
            operation,
            state,
            reason: None,
            provider_namespace: None,
            granularities: Vec::new(),
        }
    }

    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    pub fn with_provider_namespace(mut self, namespace: impl Into<String>) -> Self {
        self.provider_namespace = Some(namespace.into());
        self
    }

    pub fn with_granularities(mut self, granularities: Vec<VcsSelectionGranularity>) -> Self {
        self.granularities = granularities;
        self
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsCapabilityState {
    Supported,
    Unsupported,
    Partial,
    ProviderNative,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsOperation {
    Status,
    FileList,
    ChangesList,
    ChangesRead,
    Selection,
    SnapshotCreate,
    Restore,
    LineList,
    LineSwitch,
    SyncFetch,
    SyncPull,
    SyncPush,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsSelectionGranularity {
    None,
    Path,
    Hunk,
    ProviderNative,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsChangedFile {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<PathBuf>,
    pub status: VcsChangedFileStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<VcsChangeArea>,
    pub additions: u32,
    pub deletions: u32,
    #[serde(default)]
    pub binary: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum VcsChangeArea {
    Committed,
    Staged,
    Unstaged,
    Untracked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsChangedFileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    ProviderNative,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsChangedContentPage {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    pub offset: u32,
    pub total_lines: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u32>,
    #[serde(default)]
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsDetectionClaim {
    pub workspace: VcsWorkspace,
    pub priority: i32,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsResolveRequest {
    pub workspace_root: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_provider_id: Option<VcsProviderId>,
}

#[derive(Clone)]
pub enum VcsProviderResolution {
    Available {
        provider: Arc<dyn VcsProvider>,
        claim: VcsDetectionClaim,
    },
    Unavailable {
        workspace_root: PathBuf,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsStatusRequest {
    pub workspace_root: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsListChangesRequest {
    pub workspace_root: PathBuf,
}

/// Request to enumerate every file the provider considers part of the
/// workspace, scoped to `workspace_root`. Used by the app-server file index
/// to build a complete, ignore-aware file list without hard-coding any one VCS.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsListFilesRequest {
    pub workspace_root: PathBuf,
}

/// Result of [`VcsProvider::list_files`]: absolute paths to every file the
/// provider tracks or considers non-ignored under the requested root.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsFileListing {
    pub provider_id: VcsProviderId,
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsReadChangedContentRequest {
    pub workspace_root: PathBuf,
    pub path: PathBuf,
    pub offset: u32,
    pub limit: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<VcsChangeArea>,
    #[serde(default)]
    pub ignore_whitespace: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsSelectionRequest {
    pub workspace_root: PathBuf,
    pub paths: Vec<PathBuf>,
    pub granularity: VcsSelectionGranularity,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsSnapshotCreateRequest {
    pub workspace_root: PathBuf,
    pub message: String,
    #[serde(default)]
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsSnapshot {
    pub provider_id: VcsProviderId,
    pub id: VcsSnapshotId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsRestoreRequest {
    pub workspace_root: PathBuf,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsLineSwitchRequest {
    pub workspace_root: PathBuf,
    pub line_id: VcsLineId,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VcsSyncOperation {
    Fetch,
    Pull,
    Push,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsSyncRequest {
    pub workspace_root: PathBuf,
    pub operation: VcsSyncOperation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VcsOperationResult {
    pub provider_id: VcsProviderId,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum VcsError {
    Unavailable {
        operation: VcsOperation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_id: Option<VcsProviderId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<PathBuf>,
        message: String,
    },
    UnsupportedOperation {
        provider_id: VcsProviderId,
        operation: VcsOperation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capability: Option<VcsOperationCapability>,
        message: String,
    },
    PathInvalid {
        provider_id: VcsProviderId,
        path: PathBuf,
        message: String,
    },
    DirtyWorkspace {
        provider_id: VcsProviderId,
        operation: VcsOperation,
        message: String,
    },
    CommandFailed {
        provider_id: VcsProviderId,
        operation: VcsOperation,
        command: String,
        exit_code: Option<i32>,
        stderr: String,
    },
    ProviderNativeRequired {
        provider_id: VcsProviderId,
        operation: VcsOperation,
        namespace: String,
        message: String,
    },
}

impl std::fmt::Display for VcsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable { message, .. }
            | Self::UnsupportedOperation { message, .. }
            | Self::PathInvalid { message, .. }
            | Self::DirtyWorkspace { message, .. }
            | Self::ProviderNativeRequired { message, .. } => f.write_str(message),
            Self::CommandFailed {
                command, stderr, ..
            } => write!(f, "{command} failed: {stderr}"),
        }
    }
}

impl std::error::Error for VcsError {}
