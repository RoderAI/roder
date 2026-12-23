//! Keep short, colourised previews cheap. Decode the original tool payload only
//! when the reader asks to see or copy the complete edit.
use super::*;
use crate::workspace::control;
use serde_json::Value;
use std::{fmt::Write, sync::Arc};

pub(crate) fn change_ink(added: bool, colors: ChromeColors) -> Rgba {
    if added {
        theme::readable_ink(colors.panel, rgb(0x86dba3), rgb(0x156839))
    } else {
        theme::readable_ink(colors.panel, rgb(0xff9696), rgb(0xad303b))
    }
}

pub(crate) fn counts(added: usize, removed: usize, colors: ChromeColors) -> Div {
    div()
        .flex()
        .flex_none()
        .gap_2()
        .font_family(crate::markdown::MONO)
        .text_size(px(typography::CODE))
        .when(added > 0, |d| {
            d.child(
                div()
                    .text_color(change_ink(true, colors))
                    .child(format!("+{added}")),
            )
        })
        .when(removed > 0, |d| {
            d.child(
                div()
                    .text_color(change_ink(false, colors))
                    .child(format!("-{removed}")),
            )
        })
}

pub(super) fn ticker(patch: &roder_tui::NativeLivePatch, colors: ChromeColors) -> Div {
    div()
        .ml_4()
        .min_w_0()
        .rounded_md()
        .overflow_hidden()
        .font_family(crate::markdown::MONO)
        .text_size(px(typography::CODE))
        .line_height(px(typography::CODE_LINE))
        .children(patch.lines.iter().map(|line| {
            let (sign, code) = line.split_at(1);
            let ink = change_ink(sign == "+", colors);
            div()
                .flex()
                .w_full()
                .min_w_0()
                .h(px(typography::CODE_LINE))
                .bg(ink.opacity(0.09))
                .child(
                    div()
                        .flex_none()
                        .w(px(26.))
                        .text_center()
                        .text_color(ink)
                        .bg(ink.opacity(0.10))
                        .child(sign.to_owned()),
                )
                .child(
                    div()
                        .min_w_0()
                        .px_2()
                        .truncate()
                        .text_color(colors.ink)
                        .child(code.to_owned()),
                )
        }))
}

fn full_patch(input: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(input) else {
        return input.to_owned();
    };
    if let Some(patch) = value.get("patch").and_then(Value::as_str) {
        return patch.to_owned();
    }
    // Structured edit and write tools have no patch string. Present all their
    // lines in the same order as the preview, with a header for each edit.
    let Some(path) = value.get("path").and_then(Value::as_str) else {
        return input.to_owned();
    };
    if let Some(content) = value.get("content").and_then(Value::as_str) {
        return format!("*** Write File: {path}\n{content}");
    }
    let edits = value
        .get("edits")
        .and_then(Value::as_array)
        .map_or(std::slice::from_ref(&value), Vec::as_slice);
    let mut out = format!("*** Update File: {path}\n");
    for edit in edits {
        let (Some(old), Some(new)) = (edit["old_string"].as_str(), edit["new_string"].as_str())
        else {
            return input.to_owned();
        };
        out.push_str("@@\n");
        for (prefix, text) in [('-', old), ('+', new)] {
            for line in text.lines() {
                let _ = writeln!(out, "{prefix}{line}");
            }
        }
    }
    out
}

pub(super) fn view(
    call: &NativeToolCall,
    message: &Arc<NativeMessage>,
    row: usize,
    colors: ChromeColors,
    app: &crate::workspace::RowContext<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let key = format!("full-patch/{}", call.id);
    let expanded = app.disclosure(&key);
    // The immutable row gives this cache a fresh identity as an edit streams.
    let id = SharedString::from(format!("{key}/{:p}", Arc::as_ptr(message)));
    let cache = window.use_keyed_state(id, cx, |_, _| {
        (message.clone(), std::cell::OnceCell::<String>::new())
    });
    let id = call.id.clone();
    let controls =
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                control(
                    SharedString::from(key.clone()),
                    if expanded {
                        "Show preview"
                    } else {
                        "Show full patch"
                    },
                )
                .aria_expanded(expanded)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.set_disclosure(key.clone(), !expanded, row, cx)
                })),
            )
            .child(
                control(SharedString::from(format!("copy-patch/{id}")), "Copy patch").on_click({
                    let cache = cache.clone();
                    move |_, _, cx| {
                        let (message, text) = cache.read(cx);
                        if let Some(call) = message.tools.iter().find(|c| c.id == id) {
                            let patch = text.get_or_init(|| full_patch(&call.input)).clone();
                            cx.write_to_clipboard(ClipboardItem::new_string(patch));
                        }
                    }
                }),
            );
    let mut body = div().child(controls);
    if expanded {
        let patch = cache
            .read(cx)
            .1
            .get_or_init(|| full_patch(&call.input))
            .clone();
        return body.child(
            crate::conversation::label(SharedString::from(format!("patch/{}", call.id)), patch)
                .text_color(colors.ink),
        );
    }
    for (i, (text, ink)) in call.diff.iter().enumerate() {
        body = body.child(
            crate::conversation::label(("diff-line", i), text.clone())
                .text_color(rgb(theme::color(*ink, 0xb3bac5))),
        );
    }
    body
}

#[cfg(test)]
mod tests {
    use super::full_patch;
    use serde_json::json;

    #[test]
    fn full_patch_includes_lines_outside_preview_and_preserves_terminator() {
        let patch = format!(
            "*** Begin Patch\n*** Update File: x\n@@\n{}*** End Patch\n",
            "+α\n".repeat(100)
        );
        assert_eq!(full_patch(&json!({"patch":patch}).to_string()), patch);
    }

    #[test]
    fn structured_edits_and_writes_keep_all_hunks() {
        let edits = json!({"path":"a","edits":[
            {"old_string":"old","new_string":"new"},
            {"old_string":"b\nc","new_string":"d"}
        ]});
        assert_eq!(
            full_patch(&edits.to_string()),
            "*** Update File: a\n@@\n-old\n+new\n@@\n-b\n-c\n+d\n"
        );
        assert_eq!(
            full_patch(r#"{"path":"a","content":"line"}"#),
            "*** Write File: a\nline"
        );
    }
}
