use std::collections::BTreeMap;

use roder_protocol::{
    DesignBatchGetParams, DesignPatchOperation, DesignSpawnAgentsParams, RoderDesignNode,
};

use super::ops::{
    apply_operation, batch_get_nodes, design_node_aliases, resolve_operation_aliases,
    spawn_agent_scopes,
};
use super::storage::{design_document_path, new_design_document};
use super::*;

#[test]
fn batch_get_returns_top_level_nodes_by_default() {
    let doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let nodes = batch_get_nodes(
        &doc,
        &DesignBatchGetParams {
            workspace_id: "ws".to_string(),
            root_id: None,
            node_ids: Vec::new(),
            patterns: Vec::new(),
            parent_id: None,
            read_depth: None,
            search_depth: None,
        },
    );
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].node_type, "frame");
}

#[test]
fn node_aliases_resolve_for_reads_and_patches() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let aliases = design_node_aliases(&doc);
    assert_eq!(aliases[0].alias, "n1");
    assert_eq!(
        resolve_node_alias(&doc, "n1"),
        Some("frame-root".to_string())
    );

    let operation = resolve_operation_aliases(
        &doc,
        DesignPatchOperation::UpdateNode {
            node_id: "n1".to_string(),
            patch: serde_json::json!({ "name": "Hero" }),
        },
    );
    apply_operation(&mut doc, operation).unwrap();
    assert_eq!(doc.nodes.get("frame-root").unwrap().name, "Hero");
}

#[test]
fn set_variables_patch_can_merge_and_replace_tokens() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let mut initial = BTreeMap::new();
    initial.insert(
        "color.primary".to_string(),
        serde_json::json!({ "kind": "color", "value": "#2563eb" }),
    );
    apply_operation(
        &mut doc,
        DesignPatchOperation::SetVariables {
            variables: initial,
            replace: false,
        },
    )
    .unwrap();
    assert!(doc.variables.contains_key("color.primary"));

    let mut replacement = BTreeMap::new();
    replacement.insert(
        "space.4".to_string(),
        serde_json::json!({ "kind": "spacing", "value": 16 }),
    );
    apply_operation(
        &mut doc,
        DesignPatchOperation::SetVariables {
            variables: replacement,
            replace: true,
        },
    )
    .unwrap();
    assert!(!doc.variables.contains_key("color.primary"));
    assert!(doc.variables.contains_key("space.4"));
}

#[test]
fn design_document_path_uses_home_roder_design_project_file() {
    let path = design_document_path("Roder Desktop", "workspace-123", "root-456").unwrap();
    let file_name = path.file_name().and_then(|name| name.to_str()).unwrap();
    assert!(file_name.starts_with("roder-desktop-project_"));
    assert!(file_name.ends_with(".roderdesign"));
    assert!(
        path.parent()
            .is_some_and(|parent| parent.ends_with(".roder/design"))
    );
}

#[test]
fn editor_state_carries_selected_node_ids() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    doc.metadata.selected_node_ids = vec!["frame-root".to_string()];
    let value = serde_json::to_value(DesignEditorStateResult {
        path: "/tmp/home/.roder/design/test-project_123.roderdesign".to_string(),
        selected_node_ids: doc.metadata.selected_node_ids.clone(),
        node_aliases: design_node_aliases(&doc),
        document: doc,
        schema: None,
        rules: None,
    })
    .unwrap();
    assert_eq!(
        value
            .get("selectedNodeIds")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1)
    );
}

#[test]
fn spawn_agents_plans_container_scopes() {
    let doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let scopes = spawn_agent_scopes(
        &doc,
        &DesignSpawnAgentsParams {
            workspace_id: "ws".to_string(),
            root_id: Some("root".to_string()),
            scope_node_ids: vec!["frame-root".to_string()],
            prompt: Some("Polish this frame".to_string()),
            allow_patch: true,
            allow_export: true,
            require_review: false,
        },
    )
    .unwrap();
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].scope_node_id, "frame-root");
    assert_eq!(scopes[0].node_type, "frame");
    assert!(scopes[0].prompt.contains("Polish this frame"));
    assert!(scopes[0].prompt.contains("allowPatch=true"));
}

#[test]
fn spawn_agents_rejects_non_container_scope() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    doc.nodes.insert(
        "text-1".to_string(),
        RoderDesignNode {
            id: "text-1".to_string(),
            node_type: "text".to_string(),
            name: "Title".to_string(),
            parent_id: None,
            child_ids: Vec::new(),
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 40.0,
            rotation: None,
            opacity: None,
            visible: Some(true),
            locked: None,
            fill: None,
            stroke: None,
            extra: BTreeMap::new(),
        },
    );
    let error = spawn_agent_scopes(
        &doc,
        &DesignSpawnAgentsParams {
            workspace_id: "ws".to_string(),
            root_id: None,
            scope_node_ids: vec!["text-1".to_string()],
            prompt: None,
            allow_patch: false,
            allow_export: false,
            require_review: true,
        },
    )
    .unwrap_err();
    assert!(
        error
            .message
            .contains("frame, group, component, or instance")
    );
}

#[test]
fn patch_reorder_node_updates_root_and_child_order() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let mut frame_b = doc.nodes["frame-root"].clone();
    frame_b.id = "frame-b".to_string();
    frame_b.name = "Frame B".to_string();
    frame_b.child_ids = Vec::new();
    doc.root_ids.push(frame_b.id.clone());
    doc.nodes.insert(frame_b.id.clone(), frame_b);
    apply_operation(
        &mut doc,
        DesignPatchOperation::ReorderNode {
            node_id: "frame-b".to_string(),
            index: 0,
        },
    )
    .unwrap();
    assert_eq!(doc.root_ids.first().map(String::as_str), Some("frame-b"));

    let child_a = RoderDesignNode {
        id: "child-a".to_string(),
        node_type: "text".to_string(),
        name: "Child A".to_string(),
        parent_id: Some("frame-b".to_string()),
        child_ids: Vec::new(),
        x: 0.0,
        y: 0.0,
        width: 50.0,
        height: 20.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: None,
        stroke: None,
        extra: BTreeMap::new(),
    };
    let mut child_b = child_a.clone();
    child_b.id = "child-b".to_string();
    child_b.name = "Child B".to_string();
    doc.nodes.get_mut("frame-b").unwrap().child_ids =
        vec!["child-a".to_string(), "child-b".to_string()];
    doc.nodes.insert("child-a".to_string(), child_a);
    doc.nodes.insert("child-b".to_string(), child_b);
    apply_operation(
        &mut doc,
        DesignPatchOperation::ReorderNode {
            node_id: "child-a".to_string(),
            index: 1,
        },
    )
    .unwrap();
    assert_eq!(
        doc.nodes["frame-b"].child_ids,
        vec!["child-b".to_string(), "child-a".to_string()]
    );
}

#[test]
fn patch_insert_and_delete_updates_parent_children() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let child = RoderDesignNode {
        id: "text-1".to_string(),
        node_type: "text".to_string(),
        name: "Title".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 10.0,
        width: 200.0,
        height: 40.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: None,
        stroke: None,
        extra: BTreeMap::new(),
    };
    apply_operation(
        &mut doc,
        DesignPatchOperation::InsertNode {
            parent_id: Some("frame-root".to_string()),
            index: None,
            node: child,
        },
    )
    .unwrap();
    assert_eq!(doc.nodes["frame-root"].child_ids, vec!["text-1"]);
    apply_operation(
        &mut doc,
        DesignPatchOperation::DeleteNode {
            node_id: "text-1".to_string(),
            recursive: false,
        },
    )
    .unwrap();
    assert!(doc.nodes["frame-root"].child_ids.is_empty());
}
