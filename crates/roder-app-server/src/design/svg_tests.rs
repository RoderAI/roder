use std::collections::BTreeMap;

use base64::Engine as _;
use roder_protocol::RoderDesignNode;

use super::storage::new_design_document;
use super::svg::{document_to_svg, node_to_svg};

#[test]
fn image_nodes_export_svg_image_when_src_is_set() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let mut extra = BTreeMap::new();
    extra.insert(
        "src".to_string(),
        serde_json::Value::String("https://example.com/cat.png".to_string()),
    );
    let image = RoderDesignNode {
        id: "image-1".to_string(),
        node_type: "image".to_string(),
        name: "Hero".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 300.0,
        height: 180.0,
        rotation: Some(15.0),
        opacity: Some(0.5),
        visible: Some(true),
        locked: None,
        fill: None,
        stroke: None,
        extra,
    };
    doc.nodes.insert(image.id.clone(), image);
    let svg = node_to_svg(&doc, doc.nodes.get("image-1").unwrap());
    assert!(svg.contains("<image "));
    assert!(svg.contains(r#"href="https://example.com/cat.png""#));
    assert!(svg.contains(r#"opacity="0.5""#));
    assert!(svg.contains(r#"transform="rotate(15 "#));
    assert!(svg.contains(r#"preserveAspectRatio="xMidYMid slice""#));
}

#[test]
fn document_screenshot_svg_fallback_can_encode_data_url() {
    let doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let svg = document_to_svg(&doc);
    assert!(svg.contains("<svg"));
    assert!(svg.contains(r#"width="800""#));
    assert!(svg.contains(r#"viewBox="0 0 800 600""#));
    assert!(svg.contains(r#"<rect x="0" y="0" width="800" height="600""#));
    let data_url = format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(svg.as_bytes())
    );
    assert!(data_url.starts_with("data:image/svg+xml;base64,"));
}

#[test]
fn line_nodes_export_svg_line() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let line = RoderDesignNode {
        id: "line-1".to_string(),
        node_type: "line".to_string(),
        name: "Divider".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
        rotation: Some(90.0),
        opacity: Some(0.25),
        visible: Some(true),
        locked: None,
        fill: None,
        stroke: Some(serde_json::json!({ "kind": "color", "value": "#111827", "width": 3 })),
        extra: BTreeMap::new(),
    };
    doc.nodes.insert(line.id.clone(), line);
    let svg = node_to_svg(&doc, doc.nodes.get("line-1").unwrap());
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
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let rectangle = RoderDesignNode {
        id: "rect-1".to_string(),
        node_type: "rectangle".to_string(),
        name: "Card".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "#ffffff" })),
        stroke: Some(serde_json::json!({ "kind": "color", "value": "#111827" })),
        extra: BTreeMap::from([("cornerRadius".to_string(), serde_json::json!(18))]),
    };
    doc.nodes.insert(rectangle.id.clone(), rectangle);
    let svg = node_to_svg(&doc, doc.nodes.get("rect-1").unwrap());
    assert!(svg.contains("<rect "));
    assert!(svg.contains(r#"rx="18""#));
    assert!(svg.contains(r#"ry="18""#));
}

#[test]
fn path_and_icon_nodes_export_vector_svg() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let path = RoderDesignNode {
        id: "path-1".to_string(),
        node_type: "path".to_string(),
        name: "Curve".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 160.0,
        height: 80.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "transparent" })),
        stroke: Some(serde_json::json!({ "kind": "color", "value": "#111827", "width": 3 })),
        extra: BTreeMap::from([
            (
                "pathData".to_string(),
                serde_json::json!("M0 80 C40 0 120 0 160 80"),
            ),
            ("viewBox".to_string(), serde_json::json!("0 0 160 80")),
        ]),
    };
    let icon = RoderDesignNode {
        id: "icon-1".to_string(),
        node_type: "icon".to_string(),
        name: "Star".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 20.0,
        y: 30.0,
        width: 24.0,
        height: 24.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "#f59e0b" })),
        stroke: None,
        extra: BTreeMap::from([
            (
                "svg".to_string(),
                serde_json::json!("M12 2l3 7h7l-5.5 4.5L18 21l-6-4-6 4 1.5-7.5L2 9h7z"),
            ),
            ("viewBox".to_string(), serde_json::json!("0 0 24 24")),
        ]),
    };
    doc.nodes.insert(path.id.clone(), path);
    doc.nodes.insert(icon.id.clone(), icon);
    let path_svg = node_to_svg(&doc, doc.nodes.get("path-1").unwrap());
    let icon_svg = node_to_svg(&doc, doc.nodes.get("icon-1").unwrap());
    assert!(path_svg.contains(r#"viewBox="0 0 160 80""#));
    assert!(path_svg.contains(r#"d="M0 80 C40 0 120 0 160 80""#));
    assert!(path_svg.contains(r#"stroke-width="3""#));
    assert!(icon_svg.contains(r#"viewBox="0 0 24 24""#));
    assert!(icon_svg.contains(r##"fill="#f59e0b""##));
}

#[test]
fn prompt_nodes_export_prompt_card() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let prompt = RoderDesignNode {
        id: "prompt-1".to_string(),
        node_type: "prompt".to_string(),
        name: "Prompt".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 220.0,
        height: 120.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "#fef3c7" })),
        stroke: Some(serde_json::json!({ "kind": "color", "value": "#f59e0b" })),
        extra: BTreeMap::from([(
            "prompt".to_string(),
            serde_json::json!("Make the hero card warmer & clearer"),
        )]),
    };
    doc.nodes.insert(prompt.id.clone(), prompt);
    let svg = node_to_svg(&doc, doc.nodes.get("prompt-1").unwrap());
    assert!(svg.contains("<rect "));
    assert!(svg.contains(">Prompt</text>"));
    assert!(svg.contains("Make the hero card warmer &amp; clearer"));
}

#[test]
fn text_nodes_export_typography() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let text = RoderDesignNode {
        id: "text-1".to_string(),
        node_type: "text".to_string(),
        name: "Headline".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 200.0,
        height: 80.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "#111827" })),
        stroke: None,
        extra: BTreeMap::from([
            ("content".to_string(), serde_json::json!("Hello")),
            ("fontSize".to_string(), serde_json::json!(32)),
            ("fontWeight".to_string(), serde_json::json!(700)),
            ("textAlign".to_string(), serde_json::json!("center")),
        ]),
    };
    doc.nodes.insert(text.id.clone(), text);
    let svg = node_to_svg(&doc, doc.nodes.get("text-1").unwrap());
    assert!(svg.contains("<text "));
    assert!(svg.contains(r#"font-size="32""#));
    assert!(svg.contains(r#"font-weight="700""#));
    assert!(svg.contains(r#"text-anchor="middle""#));
    assert!(svg.contains(r#"x="100""#));
    assert!(svg.contains("Hello"));
}

#[test]
fn component_nodes_export_identity_metadata() {
    let mut doc = new_design_document(
        "Test".to_string(),
        "ws".to_string(),
        "root".to_string(),
        "/tmp/ws".to_string(),
    );
    let component = RoderDesignNode {
        id: "instance-1".to_string(),
        node_type: "instance".to_string(),
        name: "Card Instance".to_string(),
        parent_id: None,
        child_ids: Vec::new(),
        x: 10.0,
        y: 20.0,
        width: 200.0,
        height: 120.0,
        rotation: None,
        opacity: None,
        visible: Some(true),
        locked: None,
        fill: Some(serde_json::json!({ "kind": "color", "value": "#ffffff" })),
        stroke: None,
        extra: BTreeMap::from([
            (
                "componentId".to_string(),
                serde_json::json!("component:card"),
            ),
            (
                "sourceComponentId".to_string(),
                serde_json::json!("component-1"),
            ),
            (
                "overrides".to_string(),
                serde_json::json!(["fill", "width"]),
            ),
        ]),
    };
    doc.nodes.insert(component.id.clone(), component);
    let svg = node_to_svg(&doc, doc.nodes.get("instance-1").unwrap());
    assert!(svg.contains(r#"roder-design-node type="instance" id="instance-1" component-id="component:card" source-component-id="component-1" overrides="fill,width""#));
    assert!(svg.contains("<rect "));
}
