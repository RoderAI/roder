mod action_tools;
mod operations;
mod query;
mod read_tools;
mod svg;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::registration::ToolRegistrar;
use crate::workspace::Workspace;

use action_tools::{
    DesignExportNodesTool, DesignPatchTool, DesignSetVariablesTool, DesignSpawnAgentsTool,
};
use read_tools::{
    DesignBatchGetTool, DesignGuidelinesTool, DesignReadTool, DesignSnapshotLayoutTool,
    DesignVariablesTool,
};

const DESIGN_DIR_NAME: &str = "design";
const DESIGN_VERSION: &str = "0.1";

pub(crate) fn register(
    registrar: &mut ToolRegistrar<'_>,
    workspace: Workspace,
) -> anyhow::Result<()> {
    registrar
        .register(DesignReadTool {
            workspace: workspace.clone(),
        })?
        .register(DesignBatchGetTool {
            workspace: workspace.clone(),
        })?
        .register(DesignPatchTool {
            workspace: workspace.clone(),
        })?
        .register(DesignVariablesTool {
            workspace: workspace.clone(),
        })?
        .register(DesignSetVariablesTool {
            workspace: workspace.clone(),
        })?
        .register(DesignSnapshotLayoutTool {
            workspace: workspace.clone(),
        })?
        .register(DesignSpawnAgentsTool {
            workspace: workspace.clone(),
        })?
        .register(DesignGuidelinesTool)?
        .register(DesignExportNodesTool { workspace })?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DesignDocument {
    pub(super) version: String,
    pub(super) document_id: String,
    pub(super) title: String,
    pub(super) created_at: String,
    pub(super) updated_at: String,
    #[serde(default)]
    pub(super) nodes: BTreeMap<String, Value>,
    #[serde(default)]
    pub(super) root_ids: Vec<String>,
    #[serde(default)]
    pub(super) variables: BTreeMap<String, Value>,
    #[serde(default)]
    pub(super) assets: BTreeMap<String, Value>,
    #[serde(default)]
    pub(super) metadata: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BatchGetArgs {
    #[serde(default)]
    pub(super) node_ids: Vec<String>,
    #[serde(default)]
    pub(super) patterns: Vec<SearchPattern>,
    pub(super) parent_id: Option<String>,
    pub(super) read_depth: Option<u32>,
    pub(super) search_depth: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SearchPattern {
    pub(super) name: Option<String>,
    #[serde(rename = "type")]
    pub(super) node_type: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SetVariablesArgs {
    pub(super) variables: BTreeMap<String, Value>,
    #[serde(default)]
    pub(super) replace: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PatchArgs {
    pub(super) operations: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExportNodesArgs {
    pub(super) node_ids: Vec<String>,
    pub(super) output_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SpawnAgentsArgs {
    pub(super) scope_node_ids: Vec<String>,
    pub(super) prompt: Option<String>,
    pub(super) allow_patch: Option<bool>,
    pub(super) allow_export: Option<bool>,
    pub(super) require_review: Option<bool>,
}

pub(super) fn design_document_path(workspace: &Workspace) -> anyhow::Result<PathBuf> {
    let home = dirs::home_dir().context("resolve home directory for design document")?;
    Ok(home
        .join(".roder")
        .join(DESIGN_DIR_NAME)
        .join(design_document_file_name(workspace)))
}

fn design_document_file_name(workspace: &Workspace) -> String {
    let root = workspace.root();
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project");
    let slug = slugify_project_name(name);
    let stable = stable_id("project", &root.display().to_string());
    format!("{slug}-{stable}.roderdesign")
}

fn slugify_project_name(value: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in value.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "project".to_string()
    } else {
        slug.chars().take(48).collect()
    }
}

pub(super) fn load_or_create(workspace: &Workspace) -> anyhow::Result<(PathBuf, DesignDocument)> {
    let path = design_document_path(workspace)?;
    if path.exists() {
        let text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let document =
            serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
        return Ok((path, document));
    }
    let document = new_document(workspace);
    save(&path, &document)?;
    Ok((path, document))
}

fn new_document(workspace: &Workspace) -> DesignDocument {
    let now = now_iso();
    let frame_id = "frame-root".to_string();
    let mut nodes = BTreeMap::new();
    nodes.insert(
        frame_id.clone(),
        json!({
            "id": frame_id,
            "type": "frame",
            "name": "Frame",
            "parentId": null,
            "childIds": [],
            "x": 0,
            "y": 0,
            "width": 800,
            "height": 600,
            "visible": true,
            "fill": { "kind": "color", "value": "#ffffff" }
        }),
    );
    DesignDocument {
        version: DESIGN_VERSION.to_string(),
        document_id: stable_id("design", &workspace.root().display().to_string()),
        title: workspace
            .root()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Workspace")
            .to_string(),
        created_at: now.clone(),
        updated_at: now,
        nodes,
        root_ids: vec!["frame-root".to_string()],
        variables: BTreeMap::new(),
        assets: BTreeMap::new(),
        metadata: BTreeMap::from([(
            "workspaceRoot".to_string(),
            Value::String(workspace.root().display().to_string()),
        )]),
    }
}

pub(super) fn save(path: &PathBuf, document: &DesignDocument) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(document)?;
    let tmp = path.with_extension(format!("roderdesign.tmp.{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub(super) fn set_design_variables(
    document: &mut DesignDocument,
    variables: BTreeMap<String, Value>,
    replace: bool,
) {
    if replace {
        document.variables.clear();
    }
    document.variables.extend(variables);
}

pub(super) fn design_guidelines() -> Value {
    json!({
        "categories": [
            {
                "name": "workflow",
                "description": "How Roder agents should work with project-specific .roderdesign documents.",
                "guidelines": [
                    "Call design_read before editing.",
                    "Use design_batch_get to combine node reads and searches.",
                    "Apply edits with typed design_patch operations.",
                    "Run design_snapshot_layout after structural edits."
                ]
            },
            {
                "name": "layout",
                "description": "Default product layout guidance for early Design Canvas documents.",
                "guidelines": [
                    "Use frames as artboards or major containers.",
                    "Name frames and important nodes with user-recognizable labels.",
                    "Keep generated designs simple enough to map to real application components."
                ]
            }
        ]
    })
}

pub(super) fn now_iso() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

fn stable_id(prefix: &str, value: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{prefix}_{hash:016x}")
}
