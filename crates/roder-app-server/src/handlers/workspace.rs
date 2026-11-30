use roder_api::events::RoderEvent;
use roder_api::plan_review::HunkRecord;
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, not_found};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("fs/readFile", |s, p| Box::pin(s.handle_fs_read_file(p)))
        .typed("fs/readDirectory", |s, p| {
            Box::pin(s.handle_fs_read_directory(p))
        })
        .typed("command/exec", |s, p| Box::pin(s.handle_command_exec(p)))
        .typed("review/start", |s, p| Box::pin(s.handle_review_start(p)))
        .typed("review/publish", |s, p| {
            Box::pin(s.handle_review_publish(p))
        })
        .no_params("review/publishers/list", |s| {
            Box::pin(s.handle_review_publishers_list())
        })
        .typed("hunk/list", |s, p| Box::pin(s.handle_hunk_list(p)))
        .typed("hunk/read", |s, p| Box::pin(s.handle_hunk_read(p)))
        .typed("hunk/rollback", |s, p| Box::pin(s.handle_hunk_rollback(p)))
        .typed("workspace/changes/list", |s, p| {
            Box::pin(s.handle_workspace_changes_list(p))
        })
        .typed("workspace/list", |s, p| {
            Box::pin(s.handle_workspace_list(p))
        })
        .typed("workspace/create", |s, p| {
            Box::pin(s.handle_workspace_create(p))
        })
        .typed("workspace/files/status", |s, p| {
            Box::pin(s.handle_workspace_files_status(p))
        })
        .typed("workspace/files/rebuild", |s, p| {
            Box::pin(s.handle_workspace_files_rebuild(p))
        })
        .typed("workspace/files/children", |s, p| {
            Box::pin(s.handle_workspace_files_children(p))
        })
        .typed("workspace/files/query", |s, p| {
            Box::pin(s.handle_workspace_files_query(p))
        })
        .typed("workspace/files/read", |s, p| {
            Box::pin(s.handle_workspace_files_read(p))
        })
        .typed("workspace/update", |s, p| {
            Box::pin(s.handle_workspace_update(p))
        })
        .typed("workspace/forget", |s, p| {
            Box::pin(s.handle_workspace_forget(p))
        });
}

impl AppServer {
    async fn handle_hunk_list(
        &self,
        params: HunkListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let hunks = self
            .load_hunks(&params.thread_id)
            .await?
            .into_iter()
            .filter(|hunk| {
                params
                    .turn_id
                    .as_ref()
                    .is_none_or(|turn_id| &hunk.turn_id == turn_id)
                    && params
                        .review_id
                        .as_ref()
                        .is_none_or(|review_id| hunk.plan_review_id.as_ref() == Some(review_id))
            })
            .collect();
        Ok(serde_json::to_value(HunkListResult { hunks }).unwrap())
    }

    async fn handle_hunk_read(
        &self,
        params: HunkReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let hunk = self
            .load_hunks(&params.thread_id)
            .await?
            .into_iter()
            .find(|hunk| hunk.id == params.hunk_id);
        let page = hunk.map(|hunk| {
            roder_api::plan_review::page_hunk_diff(
                hunk,
                params.offset,
                params.limit.unwrap_or(100).max(1),
            )
        });
        Ok(serde_json::to_value(HunkReadResult { page }).unwrap())
    }

    async fn handle_workspace_changes_list(
        &self,
        params: WorkspaceChangesListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let changes = self
            .load_workspace_changes(&params.thread_id)
            .await?
            .into_iter()
            .filter(|change| {
                params
                    .turn_id
                    .as_ref()
                    .is_none_or(|turn_id| &change.turn_id == turn_id)
            })
            .collect();
        Ok(serde_json::to_value(WorkspaceChangesListResult { changes }).unwrap())
    }

    async fn handle_workspace_list(
        &self,
        _params: WorkspaceListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        let result = self.workspaces.list(runtime_workspace).await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_workspace_create(
        &self,
        params: WorkspaceCreateParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        let result = self.workspaces.create(runtime_workspace, params).await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_workspace_update(
        &self,
        params: WorkspaceUpdateParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        let result = self.workspaces.update(runtime_workspace, params).await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_workspace_forget(
        &self,
        params: WorkspaceForgetParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        let result = self.workspaces.forget(runtime_workspace, params).await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_hunk_rollback(
        &self,
        params: HunkRollbackParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(hunk) = self
            .load_hunks(&params.thread_id)
            .await?
            .into_iter()
            .find(|hunk| hunk.id == params.hunk_id)
        else {
            return Err(not_found(format!("unknown hunk {:?}", params.hunk_id)));
        };
        self.runtime
            .emit(RoderEvent::HunkRollbackRequested(
                roder_api::events::HunkRollbackRequested {
                    thread_id: params.thread_id.clone(),
                    turn_id: hunk.turn_id.clone(),
                    hunk_id: hunk.id.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        let error = if !params.confirmed {
            Some("rollback requires confirmation".to_string())
        } else if hunk.reverse_patch.is_none() {
            Some("rollback data is unavailable for this hunk".to_string())
        } else {
            self.apply_hunk_reverse_patch(&hunk).await.err()
        };
        self.runtime
            .emit(RoderEvent::HunkRollbackCompleted(
                roder_api::events::HunkRollbackCompleted {
                    thread_id: params.thread_id,
                    turn_id: hunk.turn_id,
                    hunk_id: hunk.id,
                    error: error.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(HunkRollbackResult {
            rolled_back: error.is_none(),
            error,
        })
        .unwrap())
    }

    async fn load_hunks(&self, thread_id: &String) -> Result<Vec<HunkRecord>, JsonRpcError> {
        let snapshot = self
            .runtime
            .load_thread(thread_id)
            .await
            .map_err(internal_error)?;
        let Some(snapshot) = snapshot else {
            return Ok(Vec::new());
        };
        Ok(snapshot
            .events
            .into_iter()
            .filter_map(|envelope| match envelope.event {
                RoderEvent::HunkRecorded(event) => Some(event.hunk),
                _ => None,
            })
            .collect())
    }

    async fn load_workspace_changes(
        &self,
        thread_id: &String,
    ) -> Result<Vec<roder_api::workspace_changes::WorkspaceChangeObservation>, JsonRpcError> {
        let snapshot = self
            .runtime
            .load_thread(thread_id)
            .await
            .map_err(internal_error)?;
        let Some(snapshot) = snapshot else {
            return Ok(Vec::new());
        };
        Ok(snapshot
            .events
            .into_iter()
            .filter_map(|envelope| match envelope.event {
                RoderEvent::WorkspaceChangeObserved(event) => Some(event.change),
                _ => None,
            })
            .collect())
    }

    async fn apply_hunk_reverse_patch(&self, hunk: &HunkRecord) -> Result<(), String> {
        let workspace = self
            .runtime
            .status()
            .await
            .workspace
            .ok_or_else(|| "rollback requires a configured workspace".to_string())?;
        let path = safe_workspace_path(std::path::Path::new(&workspace), &hunk.path)?;
        let text =
            std::fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", hunk.path))?;
        let old_text = hunk
            .diff
            .iter()
            .filter(|line| matches!(line.kind, roder_api::plan_review::HunkDiffLineKind::Removed))
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let new_text = hunk
            .diff
            .iter()
            .filter(|line| matches!(line.kind, roder_api::plan_review::HunkDiffLineKind::Added))
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if new_text.is_empty() {
            return Err("rollback cannot infer changed text for this hunk".to_string());
        }
        let Some(index) = text.find(&new_text) else {
            return Err(format!(
                "rollback conflict: expected changed text not found in {}",
                hunk.path
            ));
        };
        let mut updated = text;
        updated.replace_range(index..index + new_text.len(), &old_text);
        std::fs::write(&path, updated).map_err(|err| format!("write {}: {err}", hunk.path))?;
        Ok(())
    }
}

fn safe_workspace_path(
    workspace: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, String> {
    let path = std::path::Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(format!("rollback path escapes workspace: {relative}"));
    }
    Ok(workspace.join(path))
}
