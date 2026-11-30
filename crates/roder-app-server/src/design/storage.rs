use std::collections::BTreeMap;
use std::path::PathBuf;

use roder_protocol::{JsonRpcError, RoderDesignDocument, RoderDesignMetadata, RoderDesignNode};

use super::{internal_error, now_iso, stable_id};

const DESIGN_DIR_NAME: &str = "design";
pub(super) const DESIGN_VERSION: &str = "0.1";

pub(super) fn new_design_document(
    title: String,
    workspace_id: String,
    root_id: String,
    workspace_root: String,
) -> RoderDesignDocument {
    let now = now_iso();
    let frame_id = "frame-root".to_string();
    let mut nodes = BTreeMap::new();
    nodes.insert(
        frame_id.clone(),
        RoderDesignNode {
            id: frame_id.clone(),
            node_type: "frame".to_string(),
            name: "Frame".to_string(),
            parent_id: None,
            child_ids: Vec::new(),
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
            rotation: None,
            opacity: None,
            visible: Some(true),
            locked: None,
            fill: Some(serde_json::json!({ "kind": "color", "value": "#ffffff" })),
            stroke: None,
            extra: BTreeMap::new(),
        },
    );
    RoderDesignDocument {
        version: DESIGN_VERSION.to_string(),
        document_id: stable_id("design", &workspace_root),
        title,
        created_at: now.clone(),
        updated_at: now,
        nodes,
        root_ids: vec![frame_id],
        variables: BTreeMap::new(),
        assets: BTreeMap::new(),
        metadata: RoderDesignMetadata {
            workspace_id: Some(workspace_id),
            root_id: Some(root_id),
            workspace_root: Some(workspace_root),
            selected_node_ids: Vec::new(),
        },
    }
}

pub(super) fn design_document_path(
    project_name: &str,
    workspace_id: &str,
    root_id: &str,
) -> Result<PathBuf, JsonRpcError> {
    let home = dirs::home_dir()
        .ok_or_else(|| internal_error("resolve home directory for design document"))?;
    Ok(home
        .join(".roder")
        .join(DESIGN_DIR_NAME)
        .join(design_document_file_name(
            project_name,
            workspace_id,
            root_id,
        )))
}

fn design_document_file_name(project_name: &str, workspace_id: &str, root_id: &str) -> String {
    let slug = slugify_project_name(project_name);
    let stable = stable_id("project", &format!("{workspace_id}:{root_id}"));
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

pub(super) async fn save_design_document(
    path: &PathBuf,
    document: &RoderDesignDocument,
) -> Result<(), JsonRpcError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| internal_error(format!("create design directory: {err}")))?;
    }
    let data = serde_json::to_vec_pretty(document)
        .map_err(|err| internal_error(format!("serialize project.roderdesign: {err}")))?;
    let tmp_path = path.with_extension(format!("roderdesign.tmp.{}", std::process::id()));
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|err| internal_error(format!("write project.roderdesign temp: {err}")))?;
    tokio::fs::rename(&tmp_path, path)
        .await
        .map_err(|err| internal_error(format!("replace project.roderdesign: {err}")))?;
    Ok(())
}
