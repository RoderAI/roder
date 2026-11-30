use roder_api::policy_mode::PolicyDecision;
use roder_api::tools::{ToolCall, ToolExecutionContext};
use roder_core::policy_gate::DefaultPolicyGate;
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("vcs/status", |s, p| Box::pin(s.handle_vcs_status(p)))
        .typed("vcs/changes/list", |s, p| {
            Box::pin(s.handle_vcs_changes_list(p))
        })
        .typed("vcs/changes/read", |s, p| {
            Box::pin(s.handle_vcs_changes_read(p))
        })
        .typed("vcs/select", |s, p| Box::pin(s.handle_vcs_select(p)))
        .typed("vcs/snapshot/create", |s, p| {
            Box::pin(s.handle_vcs_snapshot_create(p))
        })
        .typed("vcs/restore", |s, p| Box::pin(s.handle_vcs_restore(p)))
        .typed("vcs/lines/list", |s, p| {
            Box::pin(s.handle_vcs_lines_list(p))
        })
        .typed("vcs/lines/switch", |s, p| {
            Box::pin(s.handle_vcs_lines_switch(p))
        })
        .typed("vcs/sync", |s, p| Box::pin(s.handle_vcs_sync(p)));
}

impl AppServer {
    async fn handle_vcs_status(
        &self,
        params: VcsWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::status(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_changes_list(
        &self,
        params: VcsChangesListParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::list_changes(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_changes_read(
        &self,
        params: VcsChangesReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::read_change(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_select(
        &self,
        params: VcsSelectionParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.enforce_vcs_mutation_policy("vcs/select", &params)
            .await?;
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::select(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_snapshot_create(
        &self,
        params: VcsSnapshotCreateParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.enforce_vcs_mutation_policy("vcs/snapshot/create", &params)
            .await?;
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::create_snapshot(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_restore(
        &self,
        params: VcsRestoreParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.enforce_vcs_mutation_policy("vcs/restore", &params)
            .await?;
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::restore(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_lines_list(
        &self,
        params: VcsWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::list_lines(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_lines_switch(
        &self,
        params: VcsLineSwitchParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.enforce_vcs_mutation_policy("vcs/lines/switch", &params)
            .await?;
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::switch_line(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_vcs_sync(
        &self,
        params: VcsSyncParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        self.enforce_vcs_mutation_policy("vcs/sync", &params)
            .await?;
        let root = self
            .vcs_workspace_root(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let result = crate::vcs::sync(
            self.runtime.registry().version_control_resolver(),
            root.root.path,
            params,
        )
        .await?;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn vcs_workspace_root(
        &self,
        workspace_id: &str,
        root_id: Option<&str>,
    ) -> Result<crate::workspaces::ResolvedWorkspaceRoot, JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        self.workspaces
            .resolve_root(runtime_workspace, workspace_id, root_id)
            .await
    }

    async fn enforce_vcs_mutation_policy<T: serde::Serialize>(
        &self,
        method: &str,
        params: &T,
    ) -> Result<(), JsonRpcError> {
        let mode = self.runtime.status().await.policy_mode;
        let tool_call = ToolCall {
            id: format!("{method}-{}", uuid::Uuid::new_v4()),
            name: method.to_string(),
            arguments: serde_json::to_value(params).unwrap_or(serde_json::Value::Null),
            raw_arguments: serde_json::to_string(params).unwrap_or_default(),
            thread_id: "app-server".to_string(),
            turn_id: method.to_string(),
        };
        let ctx =
            ToolExecutionContext::new(tool_call.thread_id.clone(), tool_call.turn_id.clone(), mode);
        let decision = DefaultPolicyGate::new()
            .decide_with_contributors(
                &tool_call,
                mode,
                &ctx,
                &self.runtime.registry().policy_contributors,
            )
            .await
            .map_err(internal_error)?;
        match decision {
            PolicyDecision::Allowed | PolicyDecision::AutoApproved { .. } => Ok(()),
            PolicyDecision::Denied { reason } => Err(JsonRpcError {
                code: -32004,
                message: format!("{method} denied by policy: {reason}"),
                data: Some(serde_json::json!({ "kind": "policy_denied" })),
            }),
            PolicyDecision::RequiresApproval { reason } => {
                let approved = self
                    .runtime
                    .request_app_server_tool_approval(tool_call, reason)
                    .await
                    .map_err(internal_error)?;
                if approved {
                    Ok(())
                } else {
                    Err(JsonRpcError {
                        code: -32004,
                        message: format!("{method} approval denied"),
                        data: Some(serde_json::json!({ "kind": "approval_denied" })),
                    })
                }
            }
        }
    }
}
