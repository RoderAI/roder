use std::path::PathBuf;

use roder_protocol::{JsonRpcError, RoderDesignDocument, RoderDesignNode};

use super::internal_error;

pub(super) async fn export_directory(
    source_path: &std::path::Path,
    output_dir: Option<&str>,
) -> Result<PathBuf, JsonRpcError> {
    let dir = output_dir.map(PathBuf::from).unwrap_or_else(|| {
        source_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(".roder")
            .join("design-exports")
    });
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| internal_error(format!("create design export dir: {err}")))?;
    Ok(dir)
}

pub(super) fn node_to_svg(document: &RoderDesignDocument, node: &RoderDesignNode) -> String {
    let width = node.width.max(1.0);
    let height = node.height.max(1.0);
    let mut body = String::new();
    render_node_svg(document, node, -node.x, -node.y, &mut body);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
    )
}

pub(super) fn document_to_svg(document: &RoderDesignDocument) -> String {
    let bounds = document_bounds(document).unwrap_or((0.0, 0.0, 800.0, 600.0));
    let (min_x, min_y, width, height) = bounds;
    let mut body = String::new();
    for root_id in &document.root_ids {
        if let Some(node) = document.nodes.get(root_id) {
            render_node_svg(document, node, -min_x, -min_y, &mut body);
        }
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}">{}</svg>"#,
        width.max(1.0),
        height.max(1.0),
        width.max(1.0),
        height.max(1.0),
        body
    )
}

fn document_bounds(document: &RoderDesignDocument) -> Option<(f64, f64, f64, f64)> {
    let mut bounds = document
        .root_ids
        .iter()
        .filter_map(|id| document.nodes.get(id))
        .map(|node| {
            (
                node.x,
                node.y,
                node.x + node.width.max(1.0),
                node.y + node.height.max(1.0),
            )
        });
    let first = bounds.next()?;
    let (min_x, min_y, max_x, max_y) = bounds.fold(first, |acc, next| {
        (
            acc.0.min(next.0),
            acc.1.min(next.1),
            acc.2.max(next.2),
            acc.3.max(next.3),
        )
    });
    Some((min_x, min_y, max_x - min_x, max_y - min_y))
}

fn render_node_svg(
    document: &RoderDesignDocument,
    node: &RoderDesignNode,
    offset_x: f64,
    offset_y: f64,
    out: &mut String,
) {
    let x = node.x + offset_x;
    let y = node.y + offset_y;
    let opacity = opacity_attr(node.opacity);
    let transform = transform_attr(node.rotation, x + node.width / 2.0, y + node.height / 2.0);
    let corner_radius = corner_radius(node.extra.get("cornerRadius"));
    let fill = paint_color(node.fill.as_ref()).unwrap_or_else(|| {
        if node.node_type == "text" {
            "#18181b".to_string()
        } else {
            "#ffffff".to_string()
        }
    });
    let stroke = paint_color(node.stroke.as_ref()).unwrap_or_else(|| "#d4d4d8".to_string());
    if node.node_type == "component" || node.node_type == "instance" {
        let source_component_id = node
            .extra
            .get("sourceComponentId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let overrides = node
            .extra
            .get("overrides")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
        out.push_str(&format!(
            r#"<!-- roder-design-node type="{}" id="{}" component-id="{}" source-component-id="{}" overrides="{}" -->"#,
            escape_xml(&node.node_type),
            escape_xml(&node.id),
            escape_xml(
                node.extra
                    .get("componentId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&node.id)
            ),
            escape_xml(source_component_id),
            escape_xml(&overrides)
        ));
    }
    match node.node_type.as_str() {
        "ellipse" => out.push_str(&format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{}" stroke="{}"{}{} />"#,
            x + node.width / 2.0,
            y + node.height / 2.0,
            node.width / 2.0,
            node.height / 2.0,
            escape_xml(&fill),
            escape_xml(&stroke),
            opacity,
            transform
        )),
        "line" => out.push_str(&format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-linecap="round"{}{} />"#,
            x,
            y,
            x + node.width,
            y + node.height,
            escape_xml(&stroke),
            stroke_width(node.stroke.as_ref()),
            opacity,
            transform
        )),
        "path" => {
            let view_box = node
                .extra
                .get("viewBox")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("0 0 {} {}", node.width.max(1.0), node.height.max(1.0)));
            let path_data = node
                .extra
                .get("pathData")
                .or_else(|| node.extra.get("d"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let path_fill = if fill == "transparent" { "none" } else { fill.as_str() };
            out.push_str(&format!(
                r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{}"{}{}><path d="{}" fill="{}" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round" /></svg>"#,
                x,
                y,
                node.width.max(1.0),
                node.height.max(1.0),
                escape_xml(&view_box),
                opacity,
                transform,
                escape_xml(path_data),
                escape_xml(path_fill),
                escape_xml(&stroke),
                stroke_width(node.stroke.as_ref())
            ));
        }
        "icon" => {
            let view_box = node
                .extra
                .get("viewBox")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("0 0 24 24");
            let path_data = node
                .extra
                .get("svg")
                .or_else(|| node.extra.get("pathData"))
                .or_else(|| node.extra.get("d"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            out.push_str(&format!(
                r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{}"{}{}><path d="{}" fill="{}" /></svg>"#,
                x,
                y,
                node.width.max(1.0),
                node.height.max(1.0),
                escape_xml(view_box),
                opacity,
                transform,
                escape_xml(path_data),
                escape_xml(&fill)
            ));
        }
        "image" => {
            if let Some(src) = node.extra.get("src").and_then(serde_json::Value::as_str) {
                if !src.is_empty() {
                    out.push_str(&format!(
                        r#"<image x="{}" y="{}" width="{}" height="{}" href="{}" preserveAspectRatio="xMidYMid slice"{}{} />"#,
                        x,
                        y,
                        node.width.max(1.0),
                        node.height.max(1.0),
                        escape_xml(src),
                        opacity,
                        transform
                    ));
                } else {
                    render_placeholder_rect(x, y, node.width, node.height, &fill, &stroke, corner_radius, &opacity, &transform, out);
                }
            } else {
                render_placeholder_rect(x, y, node.width, node.height, &fill, &stroke, corner_radius, &opacity, &transform, out);
            }
        }
        "prompt" => {
            render_placeholder_rect(x, y, node.width, node.height, &fill, &stroke, corner_radius, &opacity, &transform, out);
            out.push_str(&format!(
                r##"<text x="{}" y="{}" fill="#92400e" font-family="system-ui, sans-serif" font-size="13" font-weight="600"{}{}>Prompt</text><text x="{}" y="{}" fill="#92400e" font-family="system-ui, sans-serif" font-size="13"{}{}>{}</text>"##,
                x + 12.0,
                y + 24.0,
                opacity,
                transform,
                x + 12.0,
                y + 48.0,
                opacity,
                transform,
                escape_xml(node.extra.get("prompt").or_else(|| node.extra.get("content")).and_then(serde_json::Value::as_str).unwrap_or("Describe the design change for Roder..."))
            ));
        }
        "text" => {
            let font_size = font_size(node.extra.get("fontSize"));
            let font_weight = font_weight(node.extra.get("fontWeight"));
            let anchor = text_anchor(node.extra.get("textAlign"));
            let text_x = match anchor {
                "middle" => x + node.width / 2.0,
                "end" => x + node.width,
                _ => x,
            };
            out.push_str(&format!(
            r#"<text x="{}" y="{}" fill="{}" font-family="system-ui, sans-serif" font-size="{}" font-weight="{}" text-anchor="{}"{}{}>{}</text>"#,
            text_x,
            y + font_size,
            escape_xml(&fill),
            font_size,
            font_weight,
            anchor,
            opacity,
            transform,
            escape_xml(node.extra.get("content").and_then(serde_json::Value::as_str).unwrap_or(&node.name))
        ));
        }
        _ => render_placeholder_rect(x, y, node.width, node.height, &fill, &stroke, corner_radius, &opacity, &transform, out),
    }
    for child_id in &node.child_ids {
        if let Some(child) = document.nodes.get(child_id) {
            render_node_svg(document, child, x, y, out);
        }
    }
}

// Flat SVG attribute list mirrors the emitted <rect> element.
#[allow(clippy::too_many_arguments)]
fn render_placeholder_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: &str,
    stroke: &str,
    corner_radius: f64,
    opacity: &str,
    transform: &str,
    out: &mut String,
) {
    out.push_str(&format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" ry="{}" fill="{}" stroke="{}"{}{} />"#,
        x,
        y,
        width.max(1.0),
        height.max(1.0),
        corner_radius,
        corner_radius,
        escape_xml(fill),
        escape_xml(stroke),
        opacity,
        transform
    ));
}

fn corner_radius(value: Option<&serde_json::Value>) -> f64 {
    value
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(8.0)
        .max(0.0)
}

fn transform_attr(rotation: Option<f64>, cx: f64, cy: f64) -> String {
    let Some(rotation) = rotation else {
        return String::new();
    };
    if !rotation.is_finite() || rotation.rem_euclid(360.0) == 0.0 {
        String::new()
    } else {
        format!(
            r#" transform="rotate({} {} {})""#,
            rotation.rem_euclid(360.0),
            cx,
            cy
        )
    }
}

fn opacity_attr(opacity: Option<f64>) -> String {
    let Some(opacity) = opacity else {
        return String::new();
    };
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity >= 1.0 {
        String::new()
    } else {
        format!(r#" opacity="{opacity}""#)
    }
}

fn paint_color(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Object(map) => map
            .get("value")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        _ => None,
    }
}

fn stroke_width(value: Option<&serde_json::Value>) -> f64 {
    value
        .and_then(serde_json::Value::as_object)
        .and_then(|map| map.get("width"))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(2.0)
}

fn font_size(value: Option<&serde_json::Value>) -> f64 {
    value
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(16.0)
        .round()
        .clamp(8.0, 144.0)
}

fn font_weight(value: Option<&serde_json::Value>) -> f64 {
    let weight = value.and_then(serde_json::Value::as_f64).unwrap_or(500.0);
    ((weight / 100.0).round() * 100.0).clamp(100.0, 900.0)
}

fn text_anchor(value: Option<&serde_json::Value>) -> &'static str {
    match value.and_then(serde_json::Value::as_str) {
        Some("center") => "middle",
        Some("right") => "end",
        _ => "start",
    }
}

pub(super) fn sanitize_file_name(input: &str) -> String {
    let sanitized = input
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    sanitized
        .trim_matches('-')
        .chars()
        .take(48)
        .collect::<String>()
        .if_empty("node")
}

trait IfEmpty {
    fn if_empty(self, fallback: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
