use roder_protocol::*;

use crate::notifications;
use crate::protocol_contract::{idle_thread_status, protocol_thread_from_metadata};
use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params};
use crate::workspaces::validate_cwd;

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("thread/archive", |s, p| {
            Box::pin(s.handle_thread_archive(p))
        })
        .typed("thread/branch", |s, p| Box::pin(s.handle_thread_branch(p)))
        .typed("thread/delete", |s, p| Box::pin(s.handle_thread_delete(p)))
        .typed("thread/move", |s, p| Box::pin(s.handle_thread_move(p)))
        .typed("thread/rename", |s, p| Box::pin(s.handle_thread_rename(p)))
        .typed("thread/side/start", |s, p| {
            Box::pin(s.handle_thread_side_start(p))
        })
        .typed("thread/side/end", |s, p| {
            Box::pin(s.handle_thread_side_end(p))
        });
}

impl AppServer {
    async fn forget_thread(&self, id: &str) {
        self.protocol_threads.write().await.remove(id);
        self.protocol_thread_models.write().await.remove(id);
        roder_api::mcp_auth::clear_thread_token(id);
    }

    async fn handle_thread_archive(
        &self,
        ThreadArchiveParams { thread_id }: ThreadArchiveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let archived = self
            .runtime
            .archive_thread(&thread_id)
            .await
            .map_err(internal_error)?;
        if archived {
            self.forget_thread(&thread_id).await;
            self.sync_thread_automations(&thread_id, None);
        }
        Ok(serde_json::to_value(ThreadArchiveResult {
            thread_id,
            archived,
        })
        .unwrap())
    }

    async fn handle_thread_delete(
        &self,
        ThreadDeleteParams { thread_id }: ThreadDeleteParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let deleted = self
            .runtime
            .delete_thread(&thread_id)
            .await
            .map_err(internal_error)?;
        if deleted {
            self.forget_thread(&thread_id).await;
            self.sync_thread_automations(&thread_id, None);
        }
        Ok(serde_json::to_value(ThreadDeleteResult { thread_id, deleted }).unwrap())
    }

    async fn handle_thread_branch(
        &self,
        params: ThreadBranchParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let child = self
            .runtime
            .branch_thread(&params.thread_id, params.from_turn_id)
            .await
            .map_err(internal_error)?;
        let thread = protocol_thread_from_metadata(child, None, idle_thread_status());
        self.protocol_threads
            .write()
            .await
            .insert(thread.id.clone(), thread.clone());
        let _ = self
            .protocol_notifications
            .send(notifications::thread_started_notification(thread.clone()));
        Ok(serde_json::to_value(ThreadBranchResult {
            thread,
            prompt: None,
            images: vec![],
        })
        .unwrap())
    }

    /// The side thread is private to its caller: no `thread/started` and no
    /// entry in the registry that `thread/list` falls back to.
    async fn handle_thread_side_start(
        &self,
        ThreadSideStartParams { thread_id }: ThreadSideStartParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let side = self
            .runtime
            .start_side_thread(&thread_id)
            .await
            .map_err(internal_error)?;
        let thread = protocol_thread_from_metadata(side, None, idle_thread_status());
        Ok(serde_json::to_value(ThreadSideStartResult { thread }).unwrap())
    }

    async fn handle_thread_side_end(
        &self,
        ThreadSideEndParams { thread_id }: ThreadSideEndParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.runtime
            .end_side_thread(&thread_id)
            .await
            .map_err(internal_error)?;
        self.forget_thread(&thread_id).await;
        Ok(serde_json::to_value(ThreadSideEndResult { thread_id }).unwrap())
    }

    async fn handle_thread_rename(
        &self,
        ThreadRenameParams { thread_id, name }: ThreadRenameParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(invalid_params(
                "expected a non-empty, single-line thread name",
            ));
        }
        self.runtime
            .rename_thread(&thread_id, &name)
            .await
            .map_err(internal_error)?;
        if let Some(thread) = self.protocol_threads.write().await.get_mut(&thread_id) {
            thread.name = Some(name.clone());
            thread.preview.clone_from(&name);
        }
        Ok(serde_json::to_value(ThreadRenameResult { thread_id, name }).unwrap())
    }

    async fn handle_thread_move(
        &self,
        ThreadMoveParams {
            thread_id,
            workspace_id,
            root_id,
        }: ThreadMoveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let workspace = self.runtime.status().await.workspace;
        let resolved = self
            .workspaces
            .resolve_root(workspace, &workspace_id, root_id.as_deref())
            .await?;
        let cwd = validate_cwd(&resolved.root, Some(resolved.root.path.clone()))?;
        let root_id = resolved.root.id;
        self.runtime
            .move_thread(
                &thread_id,
                cwd.clone(),
                workspace_id.clone(),
                root_id.clone(),
            )
            .await
            .map_err(internal_error)?;
        if let Some(thread) = self.protocol_threads.write().await.get_mut(&thread_id) {
            thread.cwd.clone_from(&cwd);
            thread.workspace_id = Some(workspace_id);
            thread.root_id = Some(root_id);
        }
        self.sync_thread_automations(&thread_id, Some(&cwd));
        Ok(serde_json::to_value(ThreadMoveResult { thread_id, cwd }).unwrap())
    }
}
