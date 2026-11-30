use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use roder_api::version_control::RegistryVcsProviderResolver;
use roder_protocol::{
    JsonRpcError, JsonRpcNotification, Workspace, WorkspaceFileEntry, WorkspaceFileKind,
    WorkspaceFileQueryMatch, WorkspaceFilesChildrenParams, WorkspaceFilesChildrenResult,
    WorkspaceFilesIndexState, WorkspaceFilesQueryParams, WorkspaceFilesQueryResult,
    WorkspaceFilesReadParams, WorkspaceFilesReadResult, WorkspaceFilesRebuildParams,
    WorkspaceFilesRebuildResult, WorkspaceFilesStatus, WorkspaceFilesStatusNotification,
    WorkspaceFilesStatusParams, WorkspaceFilesStatusResult, WorkspaceRoot,
};
use tokio::sync::{Mutex, RwLock, broadcast};

use crate::server::AppServer;

mod index;
mod path_utils;
mod preview;
#[cfg(test)]
mod tests;

use index::{
    RootIndex, aggregate_status, build_root_index, direct_empty_dirs, root_status, selected_root,
    selected_roots,
};
use path_utils::{normalize_relative_path, now_ms, sort_entries};
use preview::read_file_preview;

pub(super) const DEFAULT_QUERY_LIMIT: usize = 50;
pub(super) const MAX_QUERY_LIMIT: usize = 200;
pub(super) const DEFAULT_READ_LIMIT: usize = 64 * 1024;
pub(super) const MAX_READ_LIMIT: usize = 256 * 1024;

#[derive(Debug)]
pub(crate) struct WorkspaceFileService {
    roots: RwLock<BTreeMap<String, RootCache>>,
    notifications: broadcast::Sender<JsonRpcNotification>,
    /// Serializes index builds so two concurrent requests never index the
    /// same root twice. Reads of an already-ready root skip the gate entirely.
    build_gate: Mutex<()>,
}

#[derive(Debug, Clone)]
struct RootCache {
    state: WorkspaceFilesIndexState,
    index: Option<Arc<RootIndex>>,
    build_time_ms: Option<u64>,
    indexed_at_ms: Option<i64>,
    message: Option<String>,
}

impl WorkspaceFileService {
    pub(crate) fn new(notifications: broadcast::Sender<JsonRpcNotification>) -> Self {
        Self {
            roots: RwLock::new(BTreeMap::new()),
            notifications,
            build_gate: Mutex::new(()),
        }
    }

    async fn status(
        &self,
        workspace: &Workspace,
        root_id: Option<&str>,
    ) -> Result<WorkspaceFilesStatus, JsonRpcError> {
        let roots = selected_roots(workspace, root_id)?;
        Ok(self.status_for_roots(workspace, &roots).await)
    }

    fn publish(&self, status: &WorkspaceFilesStatus) {
        // A send error only means there are no subscribers; that is fine.
        let _ = self.notifications.send(JsonRpcNotification {
            jsonrpc: "2.0".to_string(),
            method: "workspace/files/statusChanged".to_string(),
            params: serde_json::to_value(WorkspaceFilesStatusNotification {
                status: status.clone(),
            })
            .unwrap(),
        });
    }

    async fn all_ready(&self, roots: &[WorkspaceRoot]) -> bool {
        let cache = self.roots.read().await;
        roots.iter().all(|root| {
            matches!(
                cache.get(&root.path).map(|entry| entry.state),
                Some(WorkspaceFilesIndexState::Ready | WorkspaceFilesIndexState::Stale)
            )
        })
    }

    /// Flag roots as building while preserving any previously built index, so
    /// reads keep serving the last-known tree until the rebuild lands.
    async fn mark_building(&self, roots: &[WorkspaceRoot]) {
        let mut cache = self.roots.write().await;
        for root in roots {
            let index = cache.get(&root.path).and_then(|entry| entry.index.clone());
            cache.insert(
                root.path.clone(),
                RootCache {
                    state: WorkspaceFilesIndexState::Building,
                    index,
                    build_time_ms: None,
                    indexed_at_ms: None,
                    message: Some("building workspace file index".to_string()),
                },
            );
        }
    }

    async fn build_roots(
        &self,
        resolver: &RegistryVcsProviderResolver,
        roots: &[WorkspaceRoot],
    ) -> Result<(), JsonRpcError> {
        for root in roots {
            let built = build_root_index(resolver, PathBuf::from(&root.path)).await;
            let cache_entry = match built {
                Ok(index) => RootCache {
                    state: WorkspaceFilesIndexState::Ready,
                    build_time_ms: Some(index.build_time_ms),
                    indexed_at_ms: Some(now_ms()),
                    message: Some(format!(
                        "indexed {} files and {} directories",
                        index.index.files.len(),
                        index.index.directories.len()
                    )),
                    index: Some(Arc::new(index.index)),
                },
                Err(err) => RootCache {
                    state: WorkspaceFilesIndexState::Failed,
                    index: None,
                    build_time_ms: None,
                    indexed_at_ms: Some(now_ms()),
                    message: Some(format!("failed to build workspace file index: {err:#}")),
                },
            };
            self.roots
                .write()
                .await
                .insert(root.path.clone(), cache_entry);
        }
        Ok(())
    }

    /// Build `roots` under the build gate. The gate serializes concurrent
    /// builds so the same root is never indexed twice; with `force` disabled an
    /// already-ready set returns immediately after the gate confirms it. Emits
    /// a `building` notification then a final `statusChanged` around the work.
    async fn build_under_gate(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        roots: &[WorkspaceRoot],
        force: bool,
    ) -> Result<WorkspaceFilesStatus, JsonRpcError> {
        let _gate = self.build_gate.lock().await;
        if !force && self.all_ready(roots).await {
            return Ok(self.status_for_roots(workspace, roots).await);
        }
        self.mark_building(roots).await;
        self.publish(&self.status_for_roots(workspace, roots).await);
        self.build_roots(resolver, roots).await?;
        let status = self.status_for_roots(workspace, roots).await;
        self.publish(&status);
        Ok(status)
    }

    async fn rebuild(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        root_id: Option<&str>,
    ) -> Result<WorkspaceFilesStatus, JsonRpcError> {
        let roots = selected_roots(workspace, root_id)?;
        self.build_under_gate(resolver, workspace, &roots, true)
            .await
    }

    async fn ensure_ready(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        root_id: Option<&str>,
    ) -> Result<WorkspaceFilesStatus, JsonRpcError> {
        let roots = selected_roots(workspace, root_id)?;
        if self.all_ready(&roots).await {
            return Ok(self.status_for_roots(workspace, &roots).await);
        }
        self.build_under_gate(resolver, workspace, &roots, false)
            .await
    }

    async fn children(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        root_id: Option<&str>,
        path: Option<&str>,
    ) -> Result<WorkspaceFilesChildrenResult, JsonRpcError> {
        if root_id.is_none() {
            if path.as_ref().is_some_and(|path| !path.trim().is_empty()) {
                return Err(invalid_params(
                    "workspace/files/children path requires rootId",
                ));
            }
            let status = self.status(workspace, None).await?;
            let entries = workspace
                .roots
                .iter()
                .map(|root| WorkspaceFileEntry {
                    root_id: root.id.clone(),
                    root_name: root.name.clone(),
                    path: String::new(),
                    name: root.name.clone(),
                    kind: WorkspaceFileKind::Directory,
                    has_children: true,
                    size: None,
                    modified_ms: None,
                })
                .collect();
            return Ok(WorkspaceFilesChildrenResult { status, entries });
        }

        let relative_path = normalize_relative_path(path.unwrap_or_default(), true)?;
        let status = self.ensure_ready(resolver, workspace, root_id).await?;
        let root = selected_root(workspace, root_id)?;
        let index = self.ready_index(&root).await?;
        let mut entries = index.children(&root, &relative_path);
        let existing_dirs = entries
            .iter()
            .filter(|entry| entry.kind == WorkspaceFileKind::Directory)
            .map(|entry| entry.path.clone())
            .collect::<BTreeSet<_>>();
        // Empty directories have no indexed files, so they are absent from the
        // in-memory tree; a bounded depth-1 walk of just this directory is the
        // only way to surface them. It runs per expansion by necessity.
        let direct_dirs = {
            let root = root.clone();
            let relative_path = relative_path.clone();
            tokio::task::spawn_blocking(move || {
                direct_empty_dirs(&root, &relative_path, existing_dirs)
            })
            .await
            .map_err(|err| internal_error(format!("list workspace file children: {err}")))?
        };
        entries.extend(direct_dirs);
        sort_entries(&mut entries);
        Ok(WorkspaceFilesChildrenResult { status, entries })
    }

    async fn query(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        root_id: Option<&str>,
        query: &str,
        limit: Option<usize>,
    ) -> Result<WorkspaceFilesQueryResult, JsonRpcError> {
        let status = self.ensure_ready(resolver, workspace, root_id).await?;
        let roots = selected_roots(workspace, root_id)?;
        let limit = limit
            .unwrap_or(DEFAULT_QUERY_LIMIT)
            .clamp(1, MAX_QUERY_LIMIT);
        let mut candidates = Vec::new();
        for root in roots {
            let index = self.ready_index(&root).await?;
            candidates.extend(index.query(&root, query));
        }
        candidates.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.entry.path.len().cmp(&right.entry.path.len()))
                .then_with(|| left.entry.path.cmp(&right.entry.path))
                .then_with(|| left.entry.root_id.cmp(&right.entry.root_id))
        });
        candidates.truncate(limit);
        let indexed_file_count = status.file_count;
        Ok(WorkspaceFilesQueryResult {
            status,
            matches: candidates
                .into_iter()
                .map(|candidate| WorkspaceFileQueryMatch {
                    entry: candidate.entry,
                    score: candidate.score,
                    match_positions: candidate.match_positions,
                })
                .collect(),
            indexed_file_count,
        })
    }

    async fn read(
        &self,
        resolver: &RegistryVcsProviderResolver,
        workspace: &Workspace,
        root_id: &str,
        path: &str,
        offset: Option<usize>,
        limit: Option<usize>,
    ) -> Result<WorkspaceFilesReadResult, JsonRpcError> {
        self.ensure_ready(resolver, workspace, Some(root_id))
            .await?;
        let root = selected_root(workspace, Some(root_id))?;
        let relative_path = normalize_relative_path(path, false)?;
        let index = self.ready_index(&root).await?;
        let indexed = index
            .file(&relative_path)
            .ok_or_else(|| invalid_params("workspace file is not indexed"))?;
        let entry = indexed.entry(&root);
        let read_limit = limit.unwrap_or(DEFAULT_READ_LIMIT).clamp(1, MAX_READ_LIMIT);
        let root = root.clone();
        let read_offset = offset.unwrap_or(0);
        tokio::task::spawn_blocking(move || {
            read_file_preview(&root, &relative_path, entry, read_offset, read_limit)
        })
        .await
        .map_err(|err| internal_error(format!("read workspace file preview: {err}")))?
    }

    async fn ready_index(&self, root: &WorkspaceRoot) -> Result<Arc<RootIndex>, JsonRpcError> {
        let cache = self.roots.read().await;
        cache
            .get(&root.path)
            .and_then(|entry| entry.index.clone())
            .ok_or_else(|| invalid_params("workspace file index is not ready"))
    }

    async fn status_for_roots(
        &self,
        workspace: &Workspace,
        roots: &[WorkspaceRoot],
    ) -> WorkspaceFilesStatus {
        let cache = self.roots.read().await;
        let root_statuses = roots
            .iter()
            .map(|root| root_status(root, cache.get(&root.path)))
            .collect::<Vec<_>>();
        aggregate_status(workspace, root_statuses)
    }
}

pub(super) fn invalid_params(err: impl std::fmt::Display) -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: format!("Invalid params: {err}"),
        data: None,
    }
}

pub(super) fn internal_error(err: impl std::fmt::Display) -> JsonRpcError {
    let details = format!("{err:#}");
    JsonRpcError {
        code: -32000,
        message: details.clone(),
        data: Some(serde_json::json!({ "details": details })),
    }
}

impl AppServer {
    async fn resolve_workspace_files_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Workspace, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        self.workspaces
            .resolve_workspace(runtime_workspace, workspace_id)
            .await
    }

    pub async fn handle_workspace_files_status(
        &self,
        params: WorkspaceFilesStatusParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self
            .resolve_workspace_files_workspace(&params.workspace_id)
            .await?;
        Ok(serde_json::to_value(WorkspaceFilesStatusResult {
            status: self
                .workspace_files
                .status(&workspace, params.root_id.as_deref())
                .await?,
        })
        .unwrap())
    }

    pub async fn handle_workspace_files_rebuild(
        &self,
        params: WorkspaceFilesRebuildParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self
            .resolve_workspace_files_workspace(&params.workspace_id)
            .await?;
        let resolver = self.runtime.registry().version_control_resolver();
        let status = self
            .workspace_files
            .rebuild(&resolver, &workspace, params.root_id.as_deref())
            .await?;
        Ok(serde_json::to_value(WorkspaceFilesRebuildResult { status }).unwrap())
    }

    pub async fn handle_workspace_files_children(
        &self,
        params: WorkspaceFilesChildrenParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self
            .resolve_workspace_files_workspace(&params.workspace_id)
            .await?;
        let resolver = self.runtime.registry().version_control_resolver();
        Ok(serde_json::to_value(
            self.workspace_files
                .children(
                    &resolver,
                    &workspace,
                    params.root_id.as_deref(),
                    params.path.as_deref(),
                )
                .await?,
        )
        .unwrap())
    }

    pub async fn handle_workspace_files_query(
        &self,
        params: WorkspaceFilesQueryParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self
            .resolve_workspace_files_workspace(&params.workspace_id)
            .await?;
        let resolver = self.runtime.registry().version_control_resolver();
        Ok(serde_json::to_value(
            self.workspace_files
                .query(
                    &resolver,
                    &workspace,
                    params.root_id.as_deref(),
                    &params.query,
                    params.limit,
                )
                .await?,
        )
        .unwrap())
    }

    pub async fn handle_workspace_files_read(
        &self,
        params: WorkspaceFilesReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self
            .resolve_workspace_files_workspace(&params.workspace_id)
            .await?;
        let resolver = self.runtime.registry().version_control_resolver();
        Ok(serde_json::to_value(
            self.workspace_files
                .read(
                    &resolver,
                    &workspace,
                    &params.root_id,
                    &params.path,
                    params.offset,
                    params.limit,
                )
                .await?,
        )
        .unwrap())
    }
}
