use std::collections::BTreeMap;

use roder_api::tools::ToolExecutor;
use serde_json::{Value, json};

use super::action_tools::DesignPatchTool;
use super::operations::{apply_operation, reorder_node};
use super::query::{design_spawn_agent_plan, resolve_node_alias, resolve_operation_aliases};
use super::svg::node_to_svg;
use super::{DesignDocument, SpawnAgentsArgs, design_document_path, set_design_variables};
use crate::workspace::Workspace;

fn test_doc(nodes: BTreeMap<String, Value>, root_ids: Vec<&str>) -> DesignDocument {
    DesignDocument {
        version: "0.1".to_string(),
        document_id: "doc".to_string(),
        title: "Test".to_string(),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
        nodes,
        root_ids: root_ids.into_iter().map(str::to_string).collect(),
        variables: BTreeMap::new(),
        assets: BTreeMap::new(),
        metadata: BTreeMap::new(),
    }
}

#[test]
fn image_nodes_export_svg_image_when_src_is_set() {
    let document = test_doc(
        BTreeMap::from([(
            "image-1".to_string(),
            json!({
                "id": "image-1",
                "type": "image",
                "name": "Hero",
                "x": 10,
                "y": 20,
                "width": 300,
                "height": 180,
                "rotation": 15,
                "opacity": 0.5,
                "src": "https://example.com/cat.png"
            }),
        )]),
        vec!["image-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("image-1").unwrap());
    assert!(svg.contains("<image "));
    assert!(svg.contains(r#"href="https://example.com/cat.png""#));
    assert!(svg.contains(r#"opacity="0.5""#));
    assert!(svg.contains(r#"transform="rotate(15 "#));
    assert!(svg.contains(r#"preserveAspectRatio="xMidYMid slice""#));
}

#[test]
fn node_aliases_resolve_for_tool_reads_and_patches() {
    let mut document = test_doc(
        BTreeMap::from([(
            "frame-root".to_string(),
            json!({ "id": "frame-root", "type": "frame", "name": "Frame", "x": 0, "y": 0, "width": 800, "height": 600 }),
        )]),
        vec!["frame-root"],
    );
    assert_eq!(
        resolve_node_alias(&document, "n1"),
        Some("frame-root".to_string())
    );
    let operation = resolve_operation_aliases(
        &document,
        json!({ "op": "update_node", "nodeId": "n1", "patch": { "name": "Hero" } }),
    );
    apply_operation(&mut document, operation).unwrap();
    assert_eq!(
        document.nodes["frame-root"]
            .get("name")
            .and_then(Value::as_str),
        Some("Hero")
    );
}

#[test]
fn line_nodes_export_svg_line() {
    let document = test_doc(
        BTreeMap::from([(
            "line-1".to_string(),
            json!({
                "id": "line-1",
                "type": "line",
                "name": "Divider",
                "x": 10,
                "y": 20,
                "width": 100,
                "height": 50,
                "rotation": 90,
                "opacity": 0.25,
                "stroke": { "kind": "color", "value": "#111827", "width": 3 }
            }),
        )]),
        vec!["line-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("line-1").unwrap());
    assert!(svg.contains("<line "));
    assert!(svg.contains(r#"x1="0""#));
    assert!(svg.contains(r#"x2="100""#));
    assert!(svg.contains(r##"stroke="#111827""##));
    assert!(svg.contains(r#"stroke-width="3""#));
    assert!(svg.contains(r#"opacity="0.25""#));
    assert!(svg.contains(r#"transform="rotate(90 "#));
}

#[test]
fn rectangle_nodes_export_corner_radius() {
    let document = test_doc(
        BTreeMap::from([(
            "rect-1".to_string(),
            json!({
                "id": "rect-1",
                "type": "rectangle",
                "name": "Card",
                "x": 10,
                "y": 20,
                "width": 100,
                "height": 50,
                "cornerRadius": 18,
                "fill": { "kind": "color", "value": "#ffffff" },
                "stroke": { "kind": "color", "value": "#111827" }
            }),
        )]),
        vec!["rect-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("rect-1").unwrap());
    assert!(svg.contains("<rect "));
    assert!(svg.contains(r#"rx="18""#));
    assert!(svg.contains(r#"ry="18""#));
}

#[test]
fn path_and_icon_nodes_export_vector_svg() {
    let document = test_doc(
        BTreeMap::from([
            (
                "path-1".to_string(),
                json!({
                    "id": "path-1",
                    "type": "path",
                    "name": "Curve",
                    "x": 10,
                    "y": 20,
                    "width": 160,
                    "height": 80,
                    "pathData": "M0 80 C40 0 120 0 160 80",
                    "viewBox": "0 0 160 80",
                    "fill": { "kind": "color", "value": "transparent" },
                    "stroke": { "kind": "color", "value": "#111827", "width": 3 }
                }),
            ),
            (
                "icon-1".to_string(),
                json!({
                    "id": "icon-1",
                    "type": "icon",
                    "name": "Star",
                    "x": 20,
                    "y": 30,
                    "width": 24,
                    "height": 24,
                    "svg": "M12 2l3 7h7l-5.5 4.5L18 21l-6-4-6 4 1.5-7.5L2 9h7z",
                    "viewBox": "0 0 24 24",
                    "fill": { "kind": "color", "value": "#f59e0b" }
                }),
            ),
        ]),
        vec!["path-1", "icon-1"],
    );
    let path_svg = node_to_svg(&document, document.nodes.get("path-1").unwrap());
    let icon_svg = node_to_svg(&document, document.nodes.get("icon-1").unwrap());
    assert!(path_svg.contains(r#"viewBox="0 0 160 80""#));
    assert!(path_svg.contains(r#"d="M0 80 C40 0 120 0 160 80""#));
    assert!(path_svg.contains(r#"stroke-width="3""#));
    assert!(icon_svg.contains(r#"viewBox="0 0 24 24""#));
    assert!(icon_svg.contains(r##"fill="#f59e0b""##));
}

#[test]
fn prompt_nodes_export_prompt_card() {
    let document = test_doc(
        BTreeMap::from([(
            "prompt-1".to_string(),
            json!({
                "id": "prompt-1",
                "type": "prompt",
                "name": "Prompt",
                "x": 10,
                "y": 20,
                "width": 220,
                "height": 120,
                "fill": { "kind": "color", "value": "#fef3c7" },
                "stroke": { "kind": "color", "value": "#f59e0b" },
                "prompt": "Make the hero card warmer & clearer"
            }),
        )]),
        vec!["prompt-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("prompt-1").unwrap());
    assert!(svg.contains("<rect "));
    assert!(svg.contains(">Prompt</text>"));
    assert!(svg.contains("Make the hero card warmer &amp; clearer"));
}

#[test]
fn text_nodes_export_typography() {
    let document = test_doc(
        BTreeMap::from([(
            "text-1".to_string(),
            json!({
                "id": "text-1",
                "type": "text",
                "name": "Headline",
                "x": 10,
                "y": 20,
                "width": 200,
                "height": 80,
                "content": "Hello",
                "fontSize": 32,
                "fontWeight": 700,
                "textAlign": "center",
                "fill": { "kind": "color", "value": "#111827" }
            }),
        )]),
        vec!["text-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("text-1").unwrap());
    assert!(svg.contains("<text "));
    assert!(svg.contains(r#"font-size="32""#));
    assert!(svg.contains(r#"font-weight="700""#));
    assert!(svg.contains(r#"text-anchor="middle""#));
    assert!(svg.contains(r#"x="100""#));
    assert!(svg.contains("Hello"));
}

#[test]
fn component_nodes_export_identity_metadata() {
    let document = test_doc(
        BTreeMap::from([(
            "instance-1".to_string(),
            json!({
                "id": "instance-1",
                "type": "instance",
                "name": "Card Instance",
                "x": 10,
                "y": 20,
                "width": 200,
                "height": 120,
                "componentId": "component:card",
                "sourceComponentId": "component-1",
                "overrides": ["fill", "width"],
                "fill": { "kind": "color", "value": "#ffffff" }
            }),
        )]),
        vec!["instance-1"],
    );
    let svg = node_to_svg(&document, document.nodes.get("instance-1").unwrap());
    assert!(svg.contains(r#"roder-design-node type="instance" id="instance-1" component-id="component:card" source-component-id="component-1" overrides="fill,width""#));
    assert!(svg.contains("<rect "));
}

#[test]
fn set_design_variables_merges_and_replaces_tokens() {
    let mut document = test_doc(BTreeMap::new(), vec![]);
    set_design_variables(
        &mut document,
        BTreeMap::from([(
            "color.primary".to_string(),
            json!({ "kind": "color", "value": "#2563eb" }),
        )]),
        false,
    );
    assert!(document.variables.contains_key("color.primary"));

    set_design_variables(
        &mut document,
        BTreeMap::from([(
            "space.4".to_string(),
            json!({ "kind": "spacing", "value": 16 }),
        )]),
        true,
    );
    assert!(!document.variables.contains_key("color.primary"));
    assert!(document.variables.contains_key("space.4"));
}

#[test]
fn design_patch_schema_requires_operations_not_top_level_patch() {
    let workspace = Workspace::new(std::env::temp_dir()).unwrap();
    let schema = DesignPatchTool { workspace }.spec().parameters;
    assert_eq!(schema["required"], serde_json::json!(["operations"]));
    assert_eq!(schema["additionalProperties"], serde_json::json!(false));
    assert!(schema["properties"].get("patch").is_none());
    let op_schema = &schema["properties"]["operations"]["items"]["oneOf"];
    assert!(op_schema.as_array().is_some_and(|items| items.len() >= 5));
    assert!(op_schema.to_string().contains("update_node"));
    assert!(op_schema.to_string().contains("nodeId"));
}

#[test]
fn design_document_path_uses_home_roder_design_project_file() {
    let root = std::env::temp_dir().join(format!(
        "Roder Design Test {}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let workspace = Workspace::new(root.clone()).unwrap();
    let path = design_document_path(&workspace).unwrap();
    let file_name = path.file_name().and_then(|name| name.to_str()).unwrap();
    assert!(file_name.starts_with("roder-design-test-"));
    assert!(file_name.contains("-project_"));
    assert!(file_name.ends_with(".roderdesign"));
    assert!(
        path.parent()
            .is_some_and(|parent| parent.ends_with(".roder/design"))
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn reorder_node_updates_root_and_child_order() {
    let mut document = test_doc(
        BTreeMap::from([
            (
                "frame-a".to_string(),
                json!({ "id": "frame-a", "type": "frame", "name": "A", "childIds": ["text-a", "text-b"] }),
            ),
            (
                "frame-b".to_string(),
                json!({ "id": "frame-b", "type": "frame", "name": "B", "childIds": [] }),
            ),
            (
                "text-a".to_string(),
                json!({ "id": "text-a", "type": "text", "name": "A", "parentId": "frame-a", "childIds": [] }),
            ),
            (
                "text-b".to_string(),
                json!({ "id": "text-b", "type": "text", "name": "B", "parentId": "frame-a", "childIds": [] }),
            ),
        ]),
        vec!["frame-a", "frame-b"],
    );
    reorder_node(&mut document, "frame-b", 0).unwrap();
    assert_eq!(document.root_ids, vec!["frame-b", "frame-a"]);
    reorder_node(&mut document, "text-a", 1).unwrap();
    assert_eq!(
        document.nodes["frame-a"]
            .get("childIds")
            .and_then(Value::as_array),
        Some(&vec![json!("text-b"), json!("text-a")])
    );
}

#[test]
fn spawn_agents_plans_container_scopes() {
    let document = test_doc(
        BTreeMap::from([
            (
                "frame-1".to_string(),
                json!({
                    "id": "frame-1",
                    "type": "frame",
                    "name": "Hero frame",
                    "parentId": null,
                    "childIds": ["text-1"],
                    "x": 0,
                    "y": 0,
                    "width": 400,
                    "height": 240
                }),
            ),
            (
                "text-1".to_string(),
                json!({
                    "id": "text-1",
                    "type": "text",
                    "name": "Headline",
                    "parentId": "frame-1",
                    "childIds": [],
                    "x": 24,
                    "y": 24,
                    "width": 200,
                    "height": 48
                }),
            ),
        ]),
        vec!["frame-1"],
    );
    let plan = design_spawn_agent_plan(
        &document,
        &SpawnAgentsArgs {
            scope_node_ids: vec!["frame-1".to_string()],
            prompt: Some("Polish hero".to_string()),
            allow_patch: Some(true),
            allow_export: Some(true),
            require_review: Some(false),
        },
    )
    .unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(
        plan[0].get("scopeNodeId").and_then(Value::as_str),
        Some("frame-1")
    );
    assert_eq!(
        plan[0].get("scopeName").and_then(Value::as_str),
        Some("Hero frame")
    );
    assert_eq!(plan[0].get("childCount").and_then(Value::as_u64), Some(1));
}

#[test]
fn spawn_agents_rejects_non_container_scope() {
    let document = test_doc(
        BTreeMap::from([(
            "text-1".to_string(),
            json!({
                "id": "text-1",
                "type": "text",
                "name": "Headline",
                "childIds": []
            }),
        )]),
        vec!["text-1"],
    );
    let error = design_spawn_agent_plan(
        &document,
        &SpawnAgentsArgs {
            scope_node_ids: vec!["text-1".to_string()],
            prompt: None,
            allow_patch: None,
            allow_export: None,
            require_review: None,
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("expected frame, group, component, or instance"));
}
