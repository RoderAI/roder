use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde_json::json;

use crate::files::{parse, result};
use crate::workspace::Workspace;

use super::query::{batch_get, design_node_aliases, resolve_batch_get_aliases, snapshot_layout};
use super::{BatchGetArgs, design_guidelines, load_or_create};

#[derive(Debug)]
pub(super) struct DesignReadTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignBatchGetTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignVariablesTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignSnapshotLayoutTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignGuidelinesTool;

#[async_trait::async_trait]
impl ToolExecutor for DesignReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_read".to_string(),
            description: "Read or create the project-specific ~/.roder/design/<project>.roderdesign document for the AI-controlled Design canvas.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, document) = load_or_create(&workspace)?;
        Ok(result(
            call,
            format!(
                "Read {} with {} nodes.",
                workspace.display(&path),
                document.nodes.len()
            ),
            json!({ "path": workspace.display(&path), "document": document, "nodeAliases": design_node_aliases(&document) }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignBatchGetTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_batch_get".to_string(),
            description: "Read/search .roderdesign nodes by ids or patterns. Combine reads and keep depths small for large documents.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "node_ids": { "type": "array", "items": { "type": "string" } },
                    "patterns": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "type": { "type": "string" }
                            },
                            "additionalProperties": false
                        }
                    },
                    "parent_id": { "type": "string" },
                    "read_depth": { "type": "integer", "minimum": 0, "maximum": 5 },
                    "search_depth": { "type": "integer", "minimum": 0, "maximum": 12 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let args = parse::<BatchGetArgs>(&call)?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, document) = load_or_create(&workspace)?;
        let args = resolve_batch_get_aliases(&document, args);
        let nodes = batch_get(&document, &args);
        Ok(result(
            call,
            format!(
                "Read {} design nodes from {}.",
                nodes.len(),
                workspace.display(&path)
            ),
            json!({ "path": workspace.display(&path), "nodes": nodes, "nodeAliases": design_node_aliases(&document) }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignVariablesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_get_variables".to_string(),
            description: "Read variables/tokens from the project-specific ~/.roder/design/<project>.roderdesign document."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, document) = load_or_create(&workspace)?;
        Ok(result(
            call,
            format!(
                "Read {} design variables from {}.",
                document.variables.len(),
                workspace.display(&path)
            ),
            json!({ "path": workspace.display(&path), "variables": document.variables }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignSnapshotLayoutTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_snapshot_layout".to_string(),
            description:
                "Read design node layout rectangles and basic layout problems from the project-specific .roderdesign document."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        ctx.require_workspace()?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, document) = load_or_create(&workspace)?;
        let nodes = snapshot_layout(&document);
        Ok(result(
            call,
            format!(
                "Read {} layout node(s) from {}.",
                nodes.len(),
                workspace.display(&path)
            ),
            json!({ "path": workspace.display(&path), "nodes": nodes }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignGuidelinesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_get_guidelines".to_string(),
            description: "Read Roder Design Canvas guidelines for agent-driven design work."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let guidelines = design_guidelines();
        Ok(result(
            call,
            "Read Design Canvas guidelines.".to_string(),
            guidelines,
            false,
        ))
    }
}
