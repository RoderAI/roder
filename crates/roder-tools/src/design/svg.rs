use serde_json::Value;

use super::DesignDocument;

pub(super) fn node_to_svg(document: &DesignDocument, node: &Value) -> String {
    let x = node.get("x").and_then(Value::as_f64).unwrap_or_default();
    let y = node.get("y").and_then(Value::as_f64).unwrap_or_default();
    let width = node
        .get("width")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0);
    let height = node
        .get("height")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0);
    let mut body = String::new();
    render_node_svg(document, node, -x, -y, &mut body);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
    )
}

fn render_node_svg(
    document: &DesignDocument,
    node: &Value,
    offset_x: f64,
    offset_y: f64,
    out: &mut String,
) {
    let x = node.get("x").and_then(Value::as_f64).unwrap_or_default() + offset_x;
    let y = node.get("y").and_then(Value::as_f64).unwrap_or_default() + offset_y;
    let width = node
        .get("width")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0);
    let height = node
        .get("height")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0);
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("frame");
    let opacity = opacity_attr(node.get("opacity").and_then(Value::as_f64));
    let transform = transform_attr(
        node.get("rotation").and_then(Value::as_f64),
        x + width / 2.0,
        y + height / 2.0,
    );
    let corner_radius = corner_radius(node.get("cornerRadius"));
    let fill = paint_color(node.get("fill")).unwrap_or_else(|| {
        if kind == "text" {
            "#18181b".to_string()
        } else {
            "#ffffff".to_string()
        }
    });
    let stroke = paint_color(node.get("stroke")).unwrap_or_else(|| "#d4d4d8".to_string());
    if kind == "component" || kind == "instance" {
        let source_component_id = node
            .get("sourceComponentId")
            .and_then(Value::as_str)
            .unwrap_or("");
        let overrides = node
            .get("overrides")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
        out.push_str(&format!(
            r#"<!-- roder-design-node type="{}" id="{}" component-id="{}" source-component-id="{}" overrides="{}" -->"#,
            escape_xml(kind),
            escape_xml(node.get("id").and_then(Value::as_str).unwrap_or("")),
            escape_xml(
                node.get("componentId")
                    .and_then(Value::as_str)
                    .or_else(|| node.get("id").and_then(Value::as_str))
                    .unwrap_or("")
            ),
            escape_xml(source_component_id),
            escape_xml(&overrides)
        ));
    }
    match kind {
        "ellipse" => out.push_str(&format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{}" stroke="{}"{}{} />"#,
            x + width / 2.0,
            y + height / 2.0,
            width / 2.0,
            height / 2.0,
            escape_xml(&fill),
            escape_xml(&stroke),
            opacity,
            transform
        )),
        "line" => out.push_str(&format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-linecap="round"{}{} />"#,
            x,
            y,
            x + width,
            y + height,
            escape_xml(&stroke),
            stroke_width(node.get("stroke")),
            opacity,
            transform
        )),
        "path" => {
            let view_box = node
                .get("viewBox")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("0 0 {} {}", width, height));
            let path_data = node
                .get("pathData")
                .or_else(|| node.get("d"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let path_fill = if fill == "transparent" {
                "none"
            } else {
                fill.as_str()
            };
            out.push_str(&format!(
                r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{}"{}{}><path d="{}" fill="{}" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round" /></svg>"#,
                x,
                y,
                width,
                height,
                escape_xml(&view_box),
                opacity,
                transform,
                escape_xml(path_data),
                escape_xml(path_fill),
                escape_xml(&stroke),
                stroke_width(node.get("stroke"))
            ));
        }
        "icon" => {
            let view_box = node
                .get("viewBox")
                .and_then(Value::as_str)
                .unwrap_or("0 0 24 24");
            let path_data = node
                .get("svg")
                .or_else(|| node.get("pathData"))
                .or_else(|| node.get("d"))
                .and_then(Value::as_str)
                .unwrap_or("");
            out.push_str(&format!(
                r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{}"{}{}><path d="{}" fill="{}" /></svg>"#,
                x,
                y,
                width,
                height,
                escape_xml(view_box),
                opacity,
                transform,
                escape_xml(path_data),
                escape_xml(&fill)
            ));
        }
        "image" => {
            if let Some(src) = node.get("src").and_then(Value::as_str) {
                if !src.is_empty() {
                    out.push_str(&format!(
                        r#"<image x="{}" y="{}" width="{}" height="{}" href="{}" preserveAspectRatio="xMidYMid slice"{}{} />"#,
                        x,
                        y,
                        width,
                        height,
                        escape_xml(src),
                        opacity,
                        transform
                    ));
                } else {
                    render_placeholder_rect(
                        x,
                        y,
                        width,
                        height,
                        &fill,
                        &stroke,
                        corner_radius,
                        &opacity,
                        &transform,
                        out,
                    );
                }
            } else {
                render_placeholder_rect(
                    x,
                    y,
                    width,
                    height,
                    &fill,
                    &stroke,
                    corner_radius,
                    &opacity,
                    &transform,
                    out,
                );
            }
        }
        "prompt" => {
            render_placeholder_rect(
                x,
                y,
                width,
                height,
                &fill,
                &stroke,
                corner_radius,
                &opacity,
                &transform,
                out,
            );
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
                escape_xml(
                    node.get("prompt")
                        .or_else(|| node.get("content"))
                        .and_then(Value::as_str)
                        .unwrap_or("Describe the design change for Roder...")
                )
            ));
        }
        "text" => {
            let font_size = font_size(node.get("fontSize"));
            let font_weight = font_weight(node.get("fontWeight"));
            let anchor = text_anchor(node.get("textAlign"));
            let text_x = match anchor {
                "middle" => x + width / 2.0,
                "end" => x + width,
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
                escape_xml(
                    node.get("content")
                        .and_then(Value::as_str)
                        .or_else(|| node.get("name").and_then(Value::as_str))
                        .unwrap_or("Text")
                )
            ));
        }
        _ => render_placeholder_rect(
            x,
            y,
            width,
            height,
            &fill,
            &stroke,
            corner_radius,
            &opacity,
            &transform,
            out,
        ),
    }
    if let Some(children) = node.get("childIds").and_then(Value::as_array) {
        for child_id in children.iter().filter_map(Value::as_str) {
            if let Some(child) = document.nodes.get(child_id) {
                render_node_svg(document, child, x, y, out);
            }
        }
    }
}

// reason: flat SVG rect attribute list; a params struct would add noise for one private helper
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
        width,
        height,
        corner_radius,
        corner_radius,
        escape_xml(fill),
        escape_xml(stroke),
        opacity,
        transform
    ));
}

fn corner_radius(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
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

fn paint_color(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => Some(value.clone()),
        Value::Object(map) => map.get("value").and_then(Value::as_str).map(str::to_string),
        _ => None,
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
    let trimmed = sanitized
        .trim_matches('-')
        .chars()
        .take(48)
        .collect::<String>();
    if trimmed.is_empty() {
        "node".to_string()
    } else {
        trimmed
    }
}

fn stroke_width(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_object)
        .and_then(|map| map.get("width"))
        .and_then(Value::as_f64)
        .unwrap_or(2.0)
}

fn font_size(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .unwrap_or(16.0)
        .round()
        .clamp(8.0, 144.0)
}

fn font_weight(value: Option<&Value>) -> f64 {
    let weight = value.and_then(Value::as_f64).unwrap_or(500.0);
    ((weight / 100.0).round() * 100.0).clamp(100.0, 900.0)
}

fn text_anchor(value: Option<&Value>) -> &'static str {
    match value.and_then(Value::as_str) {
        Some("center") => "middle",
        Some("right") => "end",
        _ => "start",
    }
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
