use std::path::PathBuf;

use base64::Engine as _;
use roder_protocol::{
    DesignBatchGetParams, DesignBatchGetResult, DesignDocumentResult, DesignEditorStateResult,
    DesignExportNodesParams, DesignExportNodesResult, DesignExportedNode,
    DesignGetEditorStateParams, DesignGetGuidelinesParams, DesignGetScreenshotParams,
    DesignGetVariablesParams, DesignGuidelineCategory, DesignGuidelinesResult, DesignPatchParams,
    DesignPatchResult, DesignScreenshotResult, DesignSetSelectionParams, DesignSetVariablesParams,
    DesignSnapshotLayoutParams, DesignSnapshotLayoutResult, DesignSpawnAgentsParams,
    DesignSpawnAgentsResult, DesignVariablesResult, DesignWorkspaceParams, JsonRpcError,
    RoderDesignDocument,
};
use time::OffsetDateTime;

use crate::AppServer;

mod ops;
mod storage;
mod svg;
#[cfg(test)]
mod svg_tests;
#[cfg(test)]
mod tests;

use ops::{
    apply_operation, batch_get_nodes, design_node_aliases, resolve_batch_get_aliases,
    resolve_node_alias, resolve_operation_aliases, resolve_spawn_agent_aliases, snapshot_layout,
    spawn_agent_scopes,
};
use storage::{DESIGN_VERSION, design_document_path, new_design_document, save_design_document};
use svg::{document_to_svg, export_directory, node_to_svg, sanitize_file_name};

impl AppServer {
    pub(crate) async fn handle_design_get_editor_state(
        &self,
        params: DesignGetEditorStateParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        Ok(serde_json::to_value(DesignEditorStateResult {
            path: path.display().to_string(),
            selected_node_ids: document.metadata.selected_node_ids.clone(),
            node_aliases: design_node_aliases(&document),
            document,
            schema: params.include_schema.then(design_schema),
            rules: params.include_schema.then(|| DESIGN_RULES.to_string()),
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_set_selection(
        &self,
        params: DesignSetSelectionParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, mut document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let selected_node_ids = params
            .selected_node_ids
            .iter()
            .map(|node_id| {
                resolve_node_alias(&document, node_id).unwrap_or_else(|| node_id.clone())
            })
            .collect::<Vec<_>>();
        for node_id in &selected_node_ids {
            if !document.nodes.contains_key(node_id) {
                return Err(invalid_params(format!(
                    "unknown selected nodeId: {node_id}"
                )));
            }
        }
        document.metadata.selected_node_ids = selected_node_ids;
        document.updated_at = now_iso();
        save_design_document(&path, &document).await?;
        let _ = self
            .protocol_notifications
            .send(roder_protocol::JsonRpcNotification {
                jsonrpc: "2.0".to_string(),
                method: "design/selectionChanged".to_string(),
                params: serde_json::json!({
                    "path": path.display().to_string(),
                    "workspaceId": params.workspace_id,
                    "rootId": params.root_id,
                    "documentId": document.document_id,
                    "selectedNodeIds": document.metadata.selected_node_ids,
                }),
            });
        Ok(serde_json::to_value(DesignEditorStateResult {
            path: path.display().to_string(),
            selected_node_ids: document.metadata.selected_node_ids.clone(),
            node_aliases: design_node_aliases(&document),
            document,
            schema: None,
            rules: None,
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_read(
        &self,
        params: DesignWorkspaceParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        Ok(serde_json::to_value(DesignDocumentResult {
            path: path.display().to_string(),
            document,
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_batch_get(
        &self,
        params: DesignBatchGetParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let mut params = params;
        resolve_batch_get_aliases(&document, &mut params);
        let nodes = batch_get_nodes(&document, &params);
        Ok(serde_json::to_value(DesignBatchGetResult {
            path: path.display().to_string(),
            nodes,
            node_aliases: design_node_aliases(&document),
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_get_variables(
        &self,
        params: DesignGetVariablesParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        Ok(serde_json::to_value(DesignVariablesResult {
            path: path.display().to_string(),
            variables: document.variables,
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_set_variables(
        &self,
        params: DesignSetVariablesParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, mut document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        if params.replace {
            document.variables.clear();
        }
        for (key, value) in params.variables {
            document.variables.insert(key, value);
        }
        document.updated_at = now_iso();
        save_design_document(&path, &document).await?;
        let _ = self
            .protocol_notifications
            .send(roder_protocol::JsonRpcNotification {
                jsonrpc: "2.0".to_string(),
                method: "design/documentChanged".to_string(),
                params: serde_json::json!({
                    "path": path.display().to_string(),
                    "workspaceId": params.workspace_id,
                    "rootId": params.root_id,
                    "documentId": document.document_id,
                }),
            });
        Ok(serde_json::to_value(DesignPatchResult {
            path: path.display().to_string(),
            document,
            applied: 1,
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_snapshot_layout(
        &self,
        params: DesignSnapshotLayoutParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        Ok(serde_json::to_value(DesignSnapshotLayoutResult {
            path: path.display().to_string(),
            nodes: snapshot_layout(&document),
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_get_guidelines(
        &self,
        _params: DesignGetGuidelinesParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(design_guidelines()).unwrap())
    }

    pub(crate) async fn handle_design_spawn_agents(
        &self,
        params: DesignSpawnAgentsParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let mut params = params;
        resolve_spawn_agent_aliases(&document, &mut params);
        let planned = spawn_agent_scopes(&document, &params)?;
        Ok(serde_json::to_value(DesignSpawnAgentsResult {
            path: path.display().to_string(),
            planned,
            allow_patch: params.allow_patch,
            allow_export: params.allow_export,
            require_review: params.require_review,
            instructions: "Launch one Roder subagent per planned design scope. Each subagent must read design state first, stay within its scope node, and respect allowPatch/allowExport/requireReview permissions.".to_string(),
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_export_nodes(
        &self,
        params: DesignExportNodesParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        if params
            .format
            .as_deref()
            .is_some_and(|format| format != "svg")
        {
            return Err(invalid_params("only svg export is supported in this phase"));
        }
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let export_dir = export_directory(&path, params.output_dir.as_deref()).await?;
        let mut exported = Vec::new();
        for node_id in params.node_ids {
            let node_id = resolve_node_alias(&document, &node_id).unwrap_or(node_id);
            let node = document
                .nodes
                .get(&node_id)
                .ok_or_else(|| invalid_params(format!("unknown nodeId: {node_id}")))?;
            let svg = node_to_svg(&document, node);
            let file_name = format!("{}-{}.svg", sanitize_file_name(&node.name), node.id);
            let output_path = export_dir.join(file_name);
            tokio::fs::write(&output_path, svg)
                .await
                .map_err(|err| internal_error(format!("write design export: {err}")))?;
            exported.push(DesignExportedNode {
                node_id: node.id.clone(),
                path: output_path.display().to_string(),
            });
        }
        let _ = self
            .protocol_notifications
            .send(roder_protocol::JsonRpcNotification {
                jsonrpc: "2.0".to_string(),
                method: "design/exportCompleted".to_string(),
                params: serde_json::json!({
                    "path": path.display().to_string(),
                    "workspaceId": params.workspace_id,
                    "rootId": params.root_id,
                    "documentId": document.document_id,
                    "exported": exported,
                }),
            });
        Ok(serde_json::to_value(DesignExportNodesResult { exported }).unwrap())
    }

    pub(crate) async fn handle_design_get_screenshot(
        &self,
        params: DesignGetScreenshotParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        if params
            .format
            .as_deref()
            .is_some_and(|format| format != "svg")
        {
            return Err(invalid_params(
                "only svg screenshot fallback is supported in this phase",
            ));
        }
        let (path, document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let node_id = params.node_id.as_deref().map(|node_id| {
            resolve_node_alias(&document, node_id).unwrap_or_else(|| node_id.to_string())
        });
        let svg = if let Some(node_id) = &node_id {
            let node = document
                .nodes
                .get(node_id)
                .ok_or_else(|| invalid_params(format!("unknown nodeId: {node_id}")))?;
            node_to_svg(&document, node)
        } else {
            document_to_svg(&document)
        };
        let data_url = format!(
            "data:image/svg+xml;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(svg.as_bytes())
        );
        Ok(serde_json::to_value(DesignScreenshotResult {
            path: path.display().to_string(),
            node_id,
            mime_type: "image/svg+xml".to_string(),
            data_url,
        })
        .unwrap())
    }

    pub(crate) async fn handle_design_patch(
        &self,
        params: DesignPatchParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let (path, mut document) = self
            .load_or_create_design_document(&params.workspace_id, params.root_id.as_deref())
            .await?;
        let applied = params.operations.len();
        for operation in params.operations {
            let operation = resolve_operation_aliases(&document, operation);
            apply_operation(&mut document, operation)?;
        }
        document.updated_at = now_iso();
        save_design_document(&path, &document).await?;
        let _ = self
            .protocol_notifications
            .send(roder_protocol::JsonRpcNotification {
                jsonrpc: "2.0".to_string(),
                method: "design/documentChanged".to_string(),
                params: serde_json::json!({
                    "path": path.display().to_string(),
                    "workspaceId": params.workspace_id,
                    "rootId": params.root_id,
                    "documentId": document.document_id,
                }),
            });
        Ok(serde_json::to_value(DesignPatchResult {
            path: path.display().to_string(),
            document,
            applied,
        })
        .unwrap())
    }

    async fn load_or_create_design_document(
        &self,
        workspace_id: &str,
        root_id: Option<&str>,
    ) -> Result<(PathBuf, RoderDesignDocument), JsonRpcError> {
        let runtime_workspace = self.runtime.status().await.workspace;
        let resolved = self
            .workspaces
            .resolve_root(runtime_workspace, workspace_id, root_id)
            .await?;
        let path = design_document_path(&resolved.workspace.name, workspace_id, &resolved.root.id)?;
        if path.exists() {
            let data = tokio::fs::read(&path)
                .await
                .map_err(|err| internal_error(format!("read project.roderdesign: {err}")))?;
            let document = serde_json::from_slice(&data)
                .map_err(|err| invalid_params(format!("parse project.roderdesign: {err}")))?;
            return Ok((path, document));
        }
        let document = new_design_document(
            resolved.workspace.name,
            workspace_id.to_string(),
            resolved.root.id,
            resolved.root.path,
        );
        save_design_document(&path, &document).await?;
        Ok((path, document))
    }
}

fn design_guidelines() -> DesignGuidelinesResult {
    DesignGuidelinesResult {
        categories: vec![
            DesignGuidelineCategory {
                name: "workflow".to_string(),
                description: "How Roder agents should work with project-specific .roderdesign documents.".to_string(),
                guidelines: vec![
                    "Call design/get_editor_state or design_read before editing.".to_string(),
                    "Use batch reads instead of many one-node reads.".to_string(),
                    "Apply edits with typed patch operations and keep operations scoped.".to_string(),
                    "Run snapshot_layout after structural changes to catch invalid sizes or parent links.".to_string(),
                ],
            },
            DesignGuidelineCategory {
                name: "layout".to_string(),
                description: "Default product layout guidance for early Design Canvas documents.".to_string(),
                guidelines: vec![
                    "Use frames as artboards or major containers.".to_string(),
                    "Name frames and important nodes with user-recognizable labels.".to_string(),
                    "Prefer literal dimensions and colors until workspace token extraction lands.".to_string(),
                    "Keep generated designs simple enough to map to real application components.".to_string(),
                ],
            },
        ],
    }
}

pub(super) fn now_iso() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

pub(super) fn stable_id(prefix: &str, value: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{prefix}_{hash:016x}")
}

fn design_schema() -> serde_json::Value {
    serde_json::json!({
        "format": ".roderdesign",
        "version": DESIGN_VERSION,
        "nodeTypes": ["frame", "group", "text", "rectangle", "ellipse", "line", "path", "image", "icon", "component", "instance", "prompt", "annotation", "artifactRef"],
        "tools": ["design/get_editor_state", "design/batch_get", "design/patch", "design/get_variables", "design/set_variables", "design/set_selection", "design/snapshot_layout", "design/get_guidelines", "design/get_screenshot", "design/export_nodes", "design/spawn_agents"]
    })
}

const DESIGN_RULES: &str = "Use design/get_editor_state first, combine reads with design/batch_get, mutate only with typed design/patch operations, and run design/snapshot_layout after structural edits.";

pub(super) fn invalid_params(message: impl Into<String>) -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}

pub(super) fn internal_error(message: impl Into<String>) -> JsonRpcError {
    JsonRpcError {
        code: -32000,
        message: message.into(),
        data: None,
    }
}
