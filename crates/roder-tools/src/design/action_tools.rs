use anyhow::Context;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use serde_json::{Value, json};

use crate::files::{parse, result};
use crate::workspace::Workspace;

use super::operations::{apply_operation, design_patch_operation_schema};
use super::query::{
    design_spawn_agent_instructions, design_spawn_agent_plan, resolve_node_alias,
    resolve_operation_aliases,
};
use super::svg::{node_to_svg, sanitize_file_name};
use super::{
    ExportNodesArgs, PatchArgs, SetVariablesArgs, SpawnAgentsArgs, load_or_create, now_iso, save,
    set_design_variables,
};

#[derive(Debug)]
pub(super) struct DesignSetVariablesTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignPatchTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignSpawnAgentsTool {
    pub(super) workspace: Workspace,
}

#[derive(Debug)]
pub(super) struct DesignExportNodesTool {
    pub(super) workspace: Workspace,
}

#[async_trait::async_trait]
impl ToolExecutor for DesignSetVariablesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_set_variables".to_string(),
            description: "Merge or replace variables/tokens in the project-specific ~/.roder/design/<project>.roderdesign document. Prefer this over generic design_patch for token-only updates.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "variables": {
                        "type": "object",
                        "description": "Variables/tokens to merge into the design document."
                    },
                    "replace": {
                        "type": "boolean",
                        "description": "When true, clear existing variables before writing the provided variables."
                    }
                },
                "required": ["variables"],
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
        let args = parse::<SetVariablesArgs>(&call)?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, mut document) = load_or_create(&workspace)?;
        let count = args.variables.len();
        set_design_variables(&mut document, args.variables, args.replace);
        document.updated_at = now_iso();
        save(&path, &document)?;
        Ok(result(
            call,
            format!(
                "Wrote {count} design variable(s) to {}.",
                workspace.display(&path)
            ),
            json!({ "path": workspace.display(&path), "document": document, "applied": 1 }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignSpawnAgentsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_spawn_agents".to_string(),
            description: "Plan scoped Roder design subagents for container nodes. Returns validated scope metadata and permission guidance; use the plan before dispatching agent work.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "scope_node_ids": {
                        "type": "array",
                        "minItems": 1,
                        "items": { "type": "string" }
                    },
                    "prompt": { "type": "string" },
                    "allow_patch": { "type": "boolean" },
                    "allow_export": { "type": "boolean" },
                    "require_review": { "type": "boolean" }
                },
                "required": ["scope_node_ids"],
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
        let args = parse::<SpawnAgentsArgs>(&call)?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, document) = load_or_create(&workspace)?;
        let planned = design_spawn_agent_plan(&document, &args)?;
        let allow_patch = args.allow_patch.unwrap_or(false);
        let allow_export = args.allow_export.unwrap_or(true);
        let require_review = args.require_review.unwrap_or(true);
        let instructions =
            design_spawn_agent_instructions(&args, allow_patch, allow_export, require_review);
        Ok(result(
            call,
            format!(
                "Planned {} scoped design agent(s) for {}.",
                planned.len(),
                workspace.display(&path)
            ),
            json!({
                "path": workspace.display(&path),
                "planned": planned,
                "allowPatch": allow_patch,
                "allowExport": allow_export,
                "requireReview": require_review,
                "instructions": instructions
            }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignExportNodesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_export_nodes".to_string(),
            description: "Export .roderdesign nodes to SVG files. This is the current export format for Design Canvas visuals.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "node_ids": { "type": "array", "items": { "type": "string" } },
                    "output_dir": { "type": "string", "description": "Optional output directory. Defaults to .roder/design-exports under the workspace." }
                },
                "required": ["node_ids"],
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
        let args = parse::<ExportNodesArgs>(&call)?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (_path, document) = load_or_create(&workspace)?;
        let export_dir = args
            .output_dir
            .as_deref()
            .map(|dir| workspace.resolve_for_write(dir))
            .transpose()?
            .unwrap_or_else(|| {
                workspace
                    .resolve_for_write(".roder/design-exports")
                    .expect("default export path resolves")
            });
        std::fs::create_dir_all(&export_dir)?;
        let mut exported = Vec::new();
        for node_id in args.node_ids {
            let node_id = resolve_node_alias(&document, &node_id).unwrap_or(node_id);
            let node = document
                .nodes
                .get(&node_id)
                .with_context(|| format!("unknown nodeId: {node_id}"))?;
            let svg = node_to_svg(&document, node);
            let name = node.get("name").and_then(Value::as_str).unwrap_or(&node_id);
            let output_path =
                export_dir.join(format!("{}-{node_id}.svg", sanitize_file_name(name)));
            std::fs::write(&output_path, svg)?;
            exported.push(json!({ "nodeId": node_id, "path": workspace.display(&output_path) }));
        }
        Ok(result(
            call,
            format!("Exported {} design node(s).", exported.len()),
            json!({ "exported": exported }),
            false,
        ))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for DesignPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "design_patch".to_string(),
            description: "Apply typed patch operations to the project-specific ~/.roder/design/<project>.roderdesign document. Supports insert_node, update_node, delete_node, and set_variables.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "operations": {
                        "type": "array",
                        "minItems": 1,
                        "items": design_patch_operation_schema()
                    }
                },
                "required": ["operations"],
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
        let args = parse::<PatchArgs>(&call)?;
        let workspace =
            Workspace::local_from_context_or_fallback(&ctx, &self.workspace, "design tools")?;
        let (path, mut document) = load_or_create(&workspace)?;
        let applied = args.operations.len();
        for operation in args.operations {
            let operation = resolve_operation_aliases(&document, operation);
            apply_operation(&mut document, operation)?;
        }
        document.updated_at = now_iso();
        save(&path, &document)?;
        Ok(result(
            call,
            format!(
                "Applied {applied} design operation(s) to {}.",
                workspace.display(&path)
            ),
            json!({ "path": workspace.display(&path), "document": document, "applied": applied }),
            false,
        ))
    }
}
