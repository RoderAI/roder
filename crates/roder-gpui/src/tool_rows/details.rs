//! Compact field summaries and opt-in raw payloads for tool disclosures.
use super::*;
use crate::workspace::control;
use serde_json::Value;
use std::path::PathBuf;

fn summary(value: &Value) -> String {
    match value {
        Value::String(text) => text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect(),
        Value::Array(values) if values.len() == 1 => "1 item".into(),
        Value::Array(values) => format!("{} items", values.len()),
        Value::Object(fields) if fields.len() == 1 => "1 field".into(),
        Value::Object(fields) => format!("{} fields", fields.len()),
        value => value.to_string(),
    }
}

fn fields(value: &Value, colors: ChromeColors) -> Div {
    let mut body = div().flex().flex_col().gap_1();
    if let Some(object) = value.as_object() {
        for (name, value) in object.iter().take(6) {
            body = body.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.35))
                            .truncate()
                            .text_color(colors.muted)
                            .child(name.replace('_', " ")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(colors.ink)
                            .child(summary(value)),
                    ),
            );
        }
        if object.len() == 7 {
            body = body.child("1 more field");
        } else if object.len() > 7 {
            body = body.child(format!("{} more fields", object.len() - 6));
        }
    } else {
        body = body.child(summary(value));
    }
    body
}

pub(super) fn render(
    call: &NativeToolCall,
    images: &[PathBuf],
    row: usize,
    colors: ChromeColors,
    app: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let mut body = div().flex().flex_col().gap_1();
    // Open only paths resolved from the timeline's explicit local media records.
    for (i, path) in images.iter().enumerate() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = path.clone();
        let dimensions = crate::thumbnails::dimensions(&path, window, cx);
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(colors.ink)
                        .truncate()
                        .child(name.clone()),
                )
                .when_some(dimensions, |d, (w, h)| {
                    d.child(
                        crate::conversation::label(("result-size", i), format!("{w} × {h}"))
                            .flex_none(),
                    )
                })
                .child(
                    control(("open-result", i), "Open ↗")
                        .aria_label(format!("Open {name}"))
                        .on_click(move |_, _, cx| crate::images::open(path.clone(), cx)),
                ),
        );
    }
    for (kind, text) in [("input", &call.input), ("output", &call.output)] {
        if text.is_empty() || (kind == "input" && !call.diff.is_empty()) {
            continue;
        }
        let key = format!("raw-{kind}/{}", call.id);
        let raw = app.disclosure(&key, false);
        let json = serde_json::from_str::<Value>(text)
            .ok()
            .filter(|v| v.is_object() || v.is_array());
        let mut controls = div().flex().items_center().gap_2();
        if let Some(value) = json.as_ref() {
            if !raw && (kind != "output" || images.is_empty()) {
                body = body.child(fields(value, colors));
            }
            let action = if raw { "Hide" } else { "Show" };
            controls = controls.child(
                control(
                    SharedString::from(key.clone()),
                    format!("{action} raw {kind}"),
                )
                .aria_expanded(raw)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.set_disclosure(key.clone(), !raw, row, cx);
                })),
            );
        }
        let original = text.clone();
        body = body.child(
            controls.child(
                control(
                    SharedString::from(format!("copy-{kind}/{}", call.id)),
                    format!("Copy {kind}"),
                )
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(original.clone()))
                }),
            ),
        );
        if raw || json.is_none() {
            let content = json
                .as_ref()
                .and_then(|v| serde_json::to_string_pretty(v).ok())
                .unwrap_or_else(|| text.clone());
            body = body.child(
                crate::conversation::label(
                    SharedString::from(format!("{kind}/{}", call.id)),
                    content,
                )
                .text_color(if kind == "input" {
                    colors.ink
                } else {
                    colors.muted
                }),
            );
        }
    }
    body
}
