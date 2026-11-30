use anyhow::{Context, bail};
use serde_json::{Value, json};

use super::DesignDocument;

pub(super) fn design_patch_operation_schema() -> Value {
    json!({
        "oneOf": [
            {
                "type": "object",
                "properties": {
                    "op": { "const": "insert_node" },
                    "parentId": { "type": ["string", "null"], "description": "Optional parent id or simple alias such as n1." },
                    "index": { "type": "integer", "minimum": 0 },
                    "node": { "type": "object", "description": "Complete design node with id, type, name, geometry, and optional childIds." }
                },
                "required": ["op", "node"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "op": { "const": "update_node" },
                    "nodeId": { "type": "string", "description": "Canonical node id or simple alias such as n1." },
                    "patch": { "type": "object", "description": "Partial node fields to merge into the target node." }
                },
                "required": ["op", "nodeId", "patch"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "op": { "const": "delete_node" },
                    "nodeId": { "type": "string", "description": "Canonical node id or simple alias such as n1." },
                    "recursive": { "type": "boolean", "default": false }
                },
                "required": ["op", "nodeId"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "op": { "const": "reorder_node" },
                    "nodeId": { "type": "string", "description": "Canonical node id or simple alias such as n1." },
                    "index": { "type": "integer", "minimum": 0 }
                },
                "required": ["op", "nodeId", "index"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "op": { "const": "set_variables" },
                    "variables": { "type": "object" },
                    "replace": { "type": "boolean", "default": false }
                },
                "required": ["op", "variables"],
                "additionalProperties": false
            }
        ]
    })
}

pub(super) fn apply_operation(
    document: &mut DesignDocument,
    operation: Value,
) -> anyhow::Result<()> {
    let op = operation
        .get("op")
        .and_then(Value::as_str)
        .context("operation.op is required")?;
    match op {
        "insert_node" => {
            let mut node = operation.get("node").cloned().context("node is required")?;
            let id = node
                .get("id")
                .and_then(Value::as_str)
                .context("node.id is required")?
                .to_string();
            if document.nodes.contains_key(&id) {
                bail!("node id already exists: {id}");
            }
            let parent_id = operation
                .get("parentId")
                .or_else(|| operation.get("parent_id"))
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Value::Object(obj) = &mut node {
                obj.insert(
                    "parentId".to_string(),
                    parent_id.clone().map(Value::String).unwrap_or(Value::Null),
                );
            }
            if let Some(parent_id) = parent_id {
                let parent = document
                    .nodes
                    .get_mut(&parent_id)
                    .with_context(|| format!("unknown parentId: {parent_id}"))?;
                let children = parent
                    .as_object_mut()
                    .context("parent node must be an object")?
                    .entry("childIds")
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .context("parent childIds must be an array")?;
                let index = operation
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|value| value as usize)
                    .unwrap_or(children.len())
                    .min(children.len());
                children.insert(index, Value::String(id.clone()));
            } else {
                let index = operation
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|value| value as usize)
                    .unwrap_or(document.root_ids.len())
                    .min(document.root_ids.len());
                document.root_ids.insert(index, id.clone());
            }
            document.nodes.insert(id, node);
        }
        "update_node" => {
            let id = operation
                .get("nodeId")
                .or_else(|| operation.get("node_id"))
                .and_then(Value::as_str)
                .context("nodeId is required")?;
            let patch = operation
                .get("patch")
                .cloned()
                .context("patch is required")?;
            let node = document
                .nodes
                .get_mut(id)
                .with_context(|| format!("unknown nodeId: {id}"))?;
            merge_json(node, patch);
        }
        "delete_node" => {
            let id = operation
                .get("nodeId")
                .or_else(|| operation.get("node_id"))
                .and_then(Value::as_str)
                .context("nodeId is required")?;
            let recursive = operation
                .get("recursive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            delete_node(document, id, recursive)?;
        }
        "reorder_node" => {
            let id = operation
                .get("nodeId")
                .or_else(|| operation.get("node_id"))
                .and_then(Value::as_str)
                .context("nodeId is required")?;
            let index = operation
                .get("index")
                .and_then(Value::as_u64)
                .context("index is required")? as usize;
            reorder_node(document, id, index)?;
        }
        "set_variables" => {
            let variables = operation
                .get("variables")
                .and_then(Value::as_object)
                .context("variables object is required")?;
            if operation
                .get("replace")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                document.variables.clear();
            }
            for (key, value) in variables {
                document.variables.insert(key.clone(), value.clone());
            }
        }
        other => bail!("unsupported design operation: {other}"),
    }
    Ok(())
}

fn delete_node(document: &mut DesignDocument, id: &str, recursive: bool) -> anyhow::Result<()> {
    let node = document
        .nodes
        .get(id)
        .cloned()
        .with_context(|| format!("unknown nodeId: {id}"))?;
    let child_ids = node
        .get("childIds")
        .and_then(Value::as_array)
        .map(|children| {
            children
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !recursive && !child_ids.is_empty() {
        bail!("node has children; pass recursive=true");
    }
    for child_id in child_ids {
        delete_node(document, &child_id, true)?;
    }
    if let Some(parent_id) = node.get("parentId").and_then(Value::as_str) {
        if let Some(parent) = document.nodes.get_mut(parent_id)
            && let Some(children) = parent.get_mut("childIds").and_then(Value::as_array_mut)
        {
            children.retain(|child| child.as_str() != Some(id));
        }
    } else {
        document.root_ids.retain(|root_id| root_id != id);
    }
    document.nodes.remove(id);
    Ok(())
}

pub(super) fn reorder_node(
    document: &mut DesignDocument,
    id: &str,
    index: usize,
) -> anyhow::Result<()> {
    let parent_id = document
        .nodes
        .get(id)
        .with_context(|| format!("unknown nodeId: {id}"))?
        .get("parentId")
        .or_else(|| {
            document
                .nodes
                .get(id)
                .and_then(|node| node.get("parent_id"))
        })
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if let Some(parent_id) = parent_id {
        let parent = document
            .nodes
            .get_mut(&parent_id)
            .with_context(|| format!("unknown parentId: {parent_id}"))?;
        let child_ids = if parent.get("childIds").is_some() {
            parent.get_mut("childIds")
        } else {
            parent.get_mut("child_ids")
        };
        let siblings = child_ids
            .and_then(Value::as_array_mut)
            .context("parent childIds must be an array")?;
        let current_index = siblings
            .iter()
            .position(|value| value.as_str() == Some(id))
            .with_context(|| format!("node is not listed in its parent order: {id}"))?;
        let value = siblings.remove(current_index);
        let insert_at = index.min(siblings.len());
        siblings.insert(insert_at, value);
    } else {
        let current_index = document
            .root_ids
            .iter()
            .position(|value| value == id)
            .with_context(|| format!("node is not listed in root order: {id}"))?;
        let value = document.root_ids.remove(current_index);
        let insert_at = index.min(document.root_ids.len());
        document.root_ids.insert(insert_at, value);
    }
    Ok(())
}

fn merge_json(target: &mut Value, patch: Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                merge_json(target.entry(key).or_insert(Value::Null), value);
            }
        }
        (target, patch) => *target = patch,
    }
}
