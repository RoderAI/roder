use std::collections::{HashSet, VecDeque};

use anyhow::{Context, bail};
use serde_json::{Value, json};

use super::{BatchGetArgs, DesignDocument, SearchPattern, SpawnAgentsArgs};

pub(super) fn batch_get(document: &DesignDocument, args: &BatchGetArgs) -> Vec<Value> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    if args.node_ids.is_empty() && args.patterns.is_empty() {
        for id in &document.root_ids {
            push_node(
                document,
                id,
                args.read_depth.unwrap_or(1),
                &mut seen,
                &mut result,
            );
        }
        return result;
    }
    for id in &args.node_ids {
        push_node(
            document,
            id,
            args.read_depth.unwrap_or(1),
            &mut seen,
            &mut result,
        );
    }
    if !args.patterns.is_empty() {
        let roots = args
            .parent_id
            .as_ref()
            .map(|id| vec![id.clone()])
            .unwrap_or_else(|| document.root_ids.clone());
        let mut queue = VecDeque::new();
        for id in roots {
            queue.push_back((id, 0_u32));
        }
        let max_depth = args.search_depth.unwrap_or(u32::MAX);
        while let Some((id, depth)) = queue.pop_front() {
            if depth > max_depth {
                continue;
            }
            let Some(node) = document.nodes.get(&id) else {
                continue;
            };
            if args
                .patterns
                .iter()
                .any(|pattern| pattern_matches(node, pattern))
            {
                push_node(
                    document,
                    &id,
                    args.read_depth.unwrap_or(1),
                    &mut seen,
                    &mut result,
                );
            }
            if let Some(children) = node.get("childIds").and_then(Value::as_array) {
                for child_id in children.iter().filter_map(Value::as_str) {
                    queue.push_back((child_id.to_string(), depth.saturating_add(1)));
                }
            }
        }
    }
    result
}

pub(super) fn design_node_aliases(document: &DesignDocument) -> Vec<Value> {
    document
        .nodes
        .iter()
        .enumerate()
        .map(|(index, (node_id, node))| {
            json!({
                "alias": format!("n{}", index + 1),
                "nodeId": node_id,
                "name": node.get("name").and_then(Value::as_str).unwrap_or_default(),
                "type": node.get("type").and_then(Value::as_str).unwrap_or_default(),
            })
        })
        .collect()
}

pub(super) fn resolve_node_alias(document: &DesignDocument, id_or_alias: &str) -> Option<String> {
    if document.nodes.contains_key(id_or_alias) {
        return Some(id_or_alias.to_string());
    }
    let alias = id_or_alias.strip_prefix('n')?;
    let index = alias.parse::<usize>().ok()?.checked_sub(1)?;
    document.nodes.keys().nth(index).cloned()
}

pub(super) fn resolve_batch_get_aliases(
    document: &DesignDocument,
    mut args: BatchGetArgs,
) -> BatchGetArgs {
    args.node_ids = args
        .node_ids
        .into_iter()
        .map(|id| resolve_node_alias(document, &id).unwrap_or(id))
        .collect();
    args.parent_id = args
        .parent_id
        .map(|id| resolve_node_alias(document, &id).unwrap_or(id));
    args
}

pub(super) fn resolve_operation_aliases(document: &DesignDocument, mut operation: Value) -> Value {
    if let Some(object) = operation.as_object_mut() {
        for key in ["nodeId", "parentId"] {
            if let Some(value) = object.get(key).and_then(Value::as_str).map(str::to_string)
                && let Some(resolved) = resolve_node_alias(document, &value)
            {
                object.insert(key.to_string(), Value::String(resolved));
            }
        }
    }
    operation
}

fn push_node(
    document: &DesignDocument,
    id: &str,
    depth: u32,
    seen: &mut HashSet<String>,
    result: &mut Vec<Value>,
) {
    if !seen.insert(id.to_string()) {
        return;
    }
    let Some(node) = document.nodes.get(id) else {
        return;
    };
    result.push(node.clone());
    if depth == 0 {
        return;
    }
    if let Some(children) = node.get("childIds").and_then(Value::as_array) {
        for child_id in children.iter().filter_map(Value::as_str) {
            push_node(document, child_id, depth - 1, seen, result);
        }
    }
}

fn pattern_matches(node: &Value, pattern: &SearchPattern) -> bool {
    if let Some(expected_type) = &pattern.node_type
        && node.get("type").and_then(Value::as_str) != Some(expected_type.as_str())
    {
        return false;
    }
    if let Some(name) = &pattern.name {
        let actual = node.get("name").and_then(Value::as_str).unwrap_or_default();
        if !actual.to_lowercase().contains(&name.to_lowercase()) {
            return false;
        }
    }
    true
}

pub(super) fn snapshot_layout(document: &DesignDocument) -> Vec<Value> {
    let mut nodes = document
        .nodes
        .values()
        .map(|node| {
            let width = node.get("width").and_then(Value::as_f64).unwrap_or_default();
            let height = node.get("height").and_then(Value::as_f64).unwrap_or_default();
            let mut problems = Vec::new();
            if width <= 0.0 || height <= 0.0 {
                problems.push("non-positive size");
            }
            json!({
                "id": node.get("id").and_then(Value::as_str).unwrap_or_default(),
                "type": node.get("type").and_then(Value::as_str).unwrap_or_default(),
                "name": node.get("name").and_then(Value::as_str).unwrap_or_default(),
                "parentId": node.get("parentId").cloned().unwrap_or(Value::Null),
                "childIds": node.get("childIds").cloned().unwrap_or_else(|| Value::Array(Vec::new())),
                "x": node.get("x").and_then(Value::as_f64).unwrap_or_default(),
                "y": node.get("y").and_then(Value::as_f64).unwrap_or_default(),
                "width": width,
                "height": height,
                "problems": problems,
            })
        })
        .collect::<Vec<_>>();
    nodes.sort_by(|a, b| {
        a.get("id")
            .and_then(Value::as_str)
            .cmp(&b.get("id").and_then(Value::as_str))
    });
    nodes
}

pub(super) fn design_spawn_agent_plan(
    document: &DesignDocument,
    args: &SpawnAgentsArgs,
) -> anyhow::Result<Vec<Value>> {
    if args.scope_node_ids.is_empty() {
        bail!("scope_node_ids must include at least one container node id");
    }
    let mut seen = HashSet::new();
    let mut planned = Vec::new();
    for scope_id in &args.scope_node_ids {
        let scope_id = resolve_node_alias(document, scope_id).unwrap_or_else(|| scope_id.clone());
        if !seen.insert(scope_id.clone()) {
            continue;
        }
        let node = document
            .nodes
            .get(&scope_id)
            .with_context(|| format!("unknown scope node id: {scope_id}"))?;
        let node_type = node.get("type").and_then(Value::as_str).unwrap_or("node");
        if !can_scope_design_agent(node_type) {
            bail!(
                "scope node {scope_id} is type {node_type}; expected frame, group, component, or instance"
            );
        }
        let name = node
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&scope_id)
            .to_string();
        let child_count = node
            .get("childIds")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let parent_id = node
            .get("parentId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let alias = design_node_aliases(document)
            .into_iter()
            .find(|alias| alias.get("nodeId").and_then(Value::as_str) == Some(scope_id.as_str()))
            .and_then(|alias| {
                alias
                    .get("alias")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| scope_id.clone());
        planned.push(json!({
            "alias": alias,
            "scopeNodeId": scope_id,
            "scopeName": name,
            "scopeType": node_type,
            "parentId": parent_id,
            "childCount": child_count
        }));
    }
    Ok(planned)
}

fn can_scope_design_agent(node_type: &str) -> bool {
    matches!(node_type, "frame" | "group" | "component" | "instance")
}

pub(super) fn design_spawn_agent_instructions(
    args: &SpawnAgentsArgs,
    allow_patch: bool,
    allow_export: bool,
    require_review: bool,
) -> String {
    let prompt = args
        .prompt
        .as_deref()
        .filter(|prompt| !prompt.trim().is_empty())
        .unwrap_or("Improve the scoped design container while preserving neighboring frames.");
    format!(
        "{prompt}\nPermissions: allow_patch={allow_patch}, allow_export={allow_export}, require_review={require_review}. Read editor state first, batch-get scoped children before edits, and keep changes inside each scope node."
    )
}
