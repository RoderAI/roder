use std::collections::{HashSet, VecDeque};

use roder_protocol::{
    DesignBatchGetParams, DesignLayoutNode, DesignNodeAlias, DesignNodeSearchPattern,
    DesignPatchOperation, DesignSpawnAgentsParams, DesignSpawnedAgentScope, JsonRpcError,
    RoderDesignDocument, RoderDesignNode,
};

use super::invalid_params;

pub(super) fn batch_get_nodes(
    document: &RoderDesignDocument,
    params: &DesignBatchGetParams,
) -> Vec<RoderDesignNode> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    if params.node_ids.is_empty() && params.patterns.is_empty() {
        for id in &document.root_ids {
            push_node(
                document,
                id,
                params.read_depth.unwrap_or(1),
                &mut seen,
                &mut result,
            );
        }
        return result;
    }
    for id in &params.node_ids {
        push_node(
            document,
            id,
            params.read_depth.unwrap_or(1),
            &mut seen,
            &mut result,
        );
    }
    if !params.patterns.is_empty() {
        let start_ids = params
            .parent_id
            .as_ref()
            .map(|id| vec![id.clone()])
            .unwrap_or_else(|| document.root_ids.clone());
        let mut queue = VecDeque::new();
        for id in start_ids {
            queue.push_back((id, 0_u32));
        }
        let max_search_depth = params.search_depth.unwrap_or(u32::MAX);
        while let Some((id, depth)) = queue.pop_front() {
            if depth > max_search_depth {
                continue;
            }
            if let Some(node) = document.nodes.get(&id) {
                if params
                    .patterns
                    .iter()
                    .any(|pattern| pattern_matches(node, pattern))
                {
                    push_node(
                        document,
                        &id,
                        params.read_depth.unwrap_or(1),
                        &mut seen,
                        &mut result,
                    );
                }
                for child_id in &node.child_ids {
                    queue.push_back((child_id.clone(), depth.saturating_add(1)));
                }
            }
        }
    }
    result
}

pub(super) fn design_node_aliases(document: &RoderDesignDocument) -> Vec<DesignNodeAlias> {
    document
        .nodes
        .values()
        .enumerate()
        .map(|(index, node)| DesignNodeAlias {
            alias: format!("n{}", index + 1),
            node_id: node.id.clone(),
            name: node.name.clone(),
            node_type: node.node_type.clone(),
        })
        .collect()
}

pub(super) fn resolve_node_alias(
    document: &RoderDesignDocument,
    id_or_alias: &str,
) -> Option<String> {
    if document.nodes.contains_key(id_or_alias) {
        return Some(id_or_alias.to_string());
    }
    let alias = id_or_alias.strip_prefix('n')?;
    let index = alias.parse::<usize>().ok()?.checked_sub(1)?;
    document
        .nodes
        .values()
        .nth(index)
        .map(|node| node.id.clone())
}

pub(super) fn resolve_batch_get_aliases(
    document: &RoderDesignDocument,
    params: &mut DesignBatchGetParams,
) {
    for node_id in &mut params.node_ids {
        if let Some(resolved) = resolve_node_alias(document, node_id) {
            *node_id = resolved;
        }
    }
    if let Some(parent_id) = &mut params.parent_id
        && let Some(resolved) = resolve_node_alias(document, parent_id)
    {
        *parent_id = resolved;
    }
}

pub(super) fn resolve_spawn_agent_aliases(
    document: &RoderDesignDocument,
    params: &mut DesignSpawnAgentsParams,
) {
    for node_id in &mut params.scope_node_ids {
        if let Some(resolved) = resolve_node_alias(document, node_id) {
            *node_id = resolved;
        }
    }
}

pub(super) fn resolve_operation_aliases(
    document: &RoderDesignDocument,
    operation: DesignPatchOperation,
) -> DesignPatchOperation {
    match operation {
        DesignPatchOperation::InsertNode {
            parent_id,
            index,
            node,
        } => DesignPatchOperation::InsertNode {
            parent_id: parent_id.map(|id| resolve_node_alias(document, &id).unwrap_or(id)),
            index,
            node,
        },
        DesignPatchOperation::UpdateNode { node_id, patch } => DesignPatchOperation::UpdateNode {
            node_id: resolve_node_alias(document, &node_id).unwrap_or(node_id),
            patch,
        },
        DesignPatchOperation::DeleteNode { node_id, recursive } => {
            DesignPatchOperation::DeleteNode {
                node_id: resolve_node_alias(document, &node_id).unwrap_or(node_id),
                recursive,
            }
        }
        DesignPatchOperation::ReorderNode { node_id, index } => DesignPatchOperation::ReorderNode {
            node_id: resolve_node_alias(document, &node_id).unwrap_or(node_id),
            index,
        },
        DesignPatchOperation::SetVariables { variables, replace } => {
            DesignPatchOperation::SetVariables { variables, replace }
        }
    }
}

fn push_node(
    document: &RoderDesignDocument,
    node_id: &str,
    depth: u32,
    seen: &mut HashSet<String>,
    result: &mut Vec<RoderDesignNode>,
) {
    if !seen.insert(node_id.to_string()) {
        return;
    }
    let Some(node) = document.nodes.get(node_id) else {
        return;
    };
    result.push(node.clone());
    if depth == 0 {
        return;
    }
    for child_id in &node.child_ids {
        push_node(document, child_id, depth - 1, seen, result);
    }
}

fn pattern_matches(node: &RoderDesignNode, pattern: &DesignNodeSearchPattern) -> bool {
    if let Some(expected_type) = &pattern.node_type
        && &node.node_type != expected_type
    {
        return false;
    }
    if let Some(name) = &pattern.name
        && !node.name.to_lowercase().contains(&name.to_lowercase())
    {
        return false;
    }
    true
}

pub(super) fn apply_operation(
    document: &mut RoderDesignDocument,
    operation: DesignPatchOperation,
) -> Result<(), JsonRpcError> {
    match operation {
        DesignPatchOperation::InsertNode {
            parent_id,
            index,
            mut node,
        } => {
            if document.nodes.contains_key(&node.id) {
                return Err(invalid_params("node id already exists"));
            }
            node.parent_id = parent_id.clone();
            if let Some(parent_id) = parent_id {
                let parent = document
                    .nodes
                    .get_mut(&parent_id)
                    .ok_or_else(|| invalid_params("unknown parentId"))?;
                let insert_at = index
                    .unwrap_or(parent.child_ids.len())
                    .min(parent.child_ids.len());
                parent.child_ids.insert(insert_at, node.id.clone());
            } else {
                let insert_at = index
                    .unwrap_or(document.root_ids.len())
                    .min(document.root_ids.len());
                document.root_ids.insert(insert_at, node.id.clone());
            }
            document.nodes.insert(node.id.clone(), node);
        }
        DesignPatchOperation::UpdateNode { node_id, patch } => {
            let current = document
                .nodes
                .get(&node_id)
                .ok_or_else(|| invalid_params("unknown nodeId"))?;
            let mut value = serde_json::to_value(current).unwrap();
            merge_json(&mut value, patch);
            let updated: RoderDesignNode = serde_json::from_value(value)
                .map_err(|err| invalid_params(format!("invalid node patch: {err}")))?;
            document.nodes.insert(node_id, updated);
        }
        DesignPatchOperation::DeleteNode { node_id, recursive } => {
            delete_node(document, &node_id, recursive)?;
        }
        DesignPatchOperation::ReorderNode { node_id, index } => {
            reorder_node(document, &node_id, index)?;
        }
        DesignPatchOperation::SetVariables { variables, replace } => {
            if replace {
                document.variables = variables;
            } else {
                document.variables.extend(variables);
            }
        }
    }
    Ok(())
}

fn reorder_node(
    document: &mut RoderDesignDocument,
    node_id: &str,
    index: usize,
) -> Result<(), JsonRpcError> {
    let parent_id = document
        .nodes
        .get(node_id)
        .ok_or_else(|| invalid_params("unknown nodeId"))?
        .parent_id
        .clone();
    let siblings = if let Some(parent_id) = parent_id {
        &mut document
            .nodes
            .get_mut(&parent_id)
            .ok_or_else(|| invalid_params("unknown parentId"))?
            .child_ids
    } else {
        &mut document.root_ids
    };
    let current_index = siblings
        .iter()
        .position(|id| id == node_id)
        .ok_or_else(|| invalid_params("node is not listed in its parent/root order"))?;
    let node_id = siblings.remove(current_index);
    let insert_at = index.min(siblings.len());
    siblings.insert(insert_at, node_id);
    Ok(())
}

pub(super) fn snapshot_layout(document: &RoderDesignDocument) -> Vec<DesignLayoutNode> {
    let mut nodes = document
        .nodes
        .values()
        .map(|node| {
            let mut problems = Vec::new();
            if node.width <= 0.0 || node.height <= 0.0 {
                problems.push("non-positive size".to_string());
            }
            if let Some(parent_id) = &node.parent_id
                && !document.nodes.contains_key(parent_id)
            {
                problems.push("missing parent".to_string());
            }
            DesignLayoutNode {
                id: node.id.clone(),
                node_type: node.node_type.clone(),
                name: node.name.clone(),
                x: node.x,
                y: node.y,
                width: node.width,
                height: node.height,
                parent_id: node.parent_id.clone(),
                child_ids: node.child_ids.clone(),
                problems,
            }
        })
        .collect::<Vec<_>>();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    nodes
}

pub(super) fn spawn_agent_scopes(
    document: &RoderDesignDocument,
    params: &DesignSpawnAgentsParams,
) -> Result<Vec<DesignSpawnedAgentScope>, JsonRpcError> {
    let scope_ids = if params.scope_node_ids.is_empty() {
        document.root_ids.clone()
    } else {
        params.scope_node_ids.clone()
    };
    let mut planned = Vec::new();
    let mut seen = HashSet::new();
    for scope_id in scope_ids {
        if !seen.insert(scope_id.clone()) {
            continue;
        }
        let node = document
            .nodes
            .get(&scope_id)
            .ok_or_else(|| invalid_params(format!("unknown scopeNodeId: {scope_id}")))?;
        if !can_spawn_agent_for_node(node) {
            return Err(invalid_params(format!(
                "scopeNodeId must reference a frame, group, component, or instance: {scope_id}"
            )));
        }
        let base_prompt = params
            .prompt
            .as_deref()
            .filter(|prompt| !prompt.trim().is_empty())
            .unwrap_or("Improve this design scope while preserving its intent.");
        planned.push(DesignSpawnedAgentScope {
            alias: resolve_node_alias(document, &node.id)
                .and_then(|_| {
                    design_node_aliases(document)
                        .into_iter()
                        .find(|alias| alias.node_id == node.id)
                        .map(|alias| alias.alias)
                })
                .unwrap_or_else(|| node.id.clone()),
            scope_node_id: node.id.clone(),
            scope_name: node.name.clone(),
            node_type: node.node_type.clone(),
            child_count: node.child_ids.len(),
            prompt: format!(
                "{base_prompt}\n\nScope: {} ({}, {})\nPermissions: allowPatch={}, allowExport={}, requireReview={}",
                node.name,
                node.node_type,
                node.id,
                params.allow_patch,
                params.allow_export,
                params.require_review
            ),
        });
    }
    Ok(planned)
}

fn can_spawn_agent_for_node(node: &RoderDesignNode) -> bool {
    matches!(
        node.node_type.as_str(),
        "frame" | "group" | "component" | "instance"
    )
}

fn delete_node(
    document: &mut RoderDesignDocument,
    node_id: &str,
    recursive: bool,
) -> Result<(), JsonRpcError> {
    let node = document
        .nodes
        .get(node_id)
        .cloned()
        .ok_or_else(|| invalid_params("unknown nodeId"))?;
    if !recursive && !node.child_ids.is_empty() {
        return Err(invalid_params("node has children; pass recursive=true"));
    }
    for child_id in node.child_ids.clone() {
        delete_node(document, &child_id, true)?;
    }
    if let Some(parent_id) = node.parent_id {
        if let Some(parent) = document.nodes.get_mut(&parent_id) {
            parent.child_ids.retain(|id| id != node_id);
        }
    } else {
        document.root_ids.retain(|id| id != node_id);
    }
    document.nodes.remove(node_id);
    Ok(())
}

pub(super) fn merge_json(target: &mut serde_json::Value, patch: serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(target), serde_json::Value::Object(patch)) => {
            for (key, value) in patch {
                merge_json(target.entry(key).or_insert(serde_json::Value::Null), value);
            }
        }
        (target, patch) => *target = patch,
    }
}
