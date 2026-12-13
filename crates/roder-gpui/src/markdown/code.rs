use super::{Block, MONO, Renderer};
use crate::{
    theme::{ChromeColors, readable_ink},
    typography,
    workspace::control,
};
use gpui::{prelude::*, *};
use roder_tui::syntax::{SyntaxKind, fenced_code_tokens};
use std::ops::Range;

fn syntax_runs(
    text: &str,
    language: &str,
    colors: ChromeColors,
    accent: Rgba,
) -> Vec<(Range<usize>, HighlightStyle)> {
    // Large pasted logs and generated data should remain a single shaped
    // text block, without creating tens of thousands of style ranges.
    if text.len() > 64 * 1024 || language.is_empty() {
        return Vec::new();
    }
    let tokens = fenced_code_tokens(text, language);
    if tokens.is_empty() {
        return Vec::new();
    }
    let pair = |light, dark| readable_ink(colors.panel, rgb(light), rgb(dark));
    let keyword = if accent == colors.ink {
        pair(0xc3a3ff, 0x7134ae)
    } else {
        readable_ink(colors.panel, accent, accent)
    };
    let comment = readable_ink(colors.panel, colors.muted, colors.muted);
    let string = pair(0xa9d8a5, 0x206038);
    let number = pair(0xe8bc8a, 0x965016);
    let function = pair(0x99c8f5, 0x195b96);
    tokens
        .into_iter()
        .map(|(range, kind)| {
            let color = match kind {
                SyntaxKind::Keyword | SyntaxKind::Type => keyword,
                SyntaxKind::Comment => comment,
                SyntaxKind::String => string,
                SyntaxKind::Number => number,
                SyntaxKind::Function | SyntaxKind::Macro => function,
                SyntaxKind::Plain => colors.ink,
            };
            (
                range,
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            )
        })
        .collect()
}

impl Renderer<'_> {
    pub(super) fn code(&mut self, mut block: Block, language: String, index: usize) -> AnyElement {
        let original = block.text.clone();
        // The final line terminator belongs on the clipboard, not on a blank
        // extra row at the bottom of each code block.
        block.trim_code_terminator();
        block.runs = syntax_runs(&block.text, &language, self.colors, self.accent);
        let colors = self.colors;
        let code = div()
            .flex_none()
            .font_family(MONO)
            .text_size(px(typography::CODE))
            .line_height(px(typography::CODE_LINE))
            .text_color(colors.ink)
            .whitespace_nowrap();
        div()
            .w_full()
            .min_w_0()
            .rounded(px(8.))
            .bg(colors.panel)
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl_3()
                    .pr_1()
                    .py_1()
                    .text_size(px(typography::SMALL))
                    .line_height(px(16.))
                    .text_color(colors.muted)
                    .child(div().flex_1().min_w_0().truncate().child(language))
                    .child(
                        control(("copy-code", index), "Copy code").on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(original.clone()))
                        }),
                    ),
            )
            .child(
                div()
                    .id(("code-body", index))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .px_3()
                    .pt(px(3.))
                    .pb(px(10.))
                    .child(self.text(block, code)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{ChromeColors, syntax_runs};

    #[test]
    fn code_colors_leave_plain_text_and_oversized_logs_unstyled() {
        let c = ChromeColors::new(None);
        let example = "let name = \"café\"; // label";
        let runs = syntax_runs(example, "rust", c, c.ink);
        let tokens: Vec<_> = runs
            .iter()
            .map(|(range, _)| &example[range.clone()])
            .collect();
        assert_eq!(tokens, ["let", "\"café\"", "// label"]);
        assert_ne!(runs[0].1.color, runs[1].1.color);
        assert!(syntax_runs(example, "text", c, c.ink).is_empty());
        assert!(syntax_runs(&example.repeat(4000), "rust", c, c.ink).is_empty());
    }
}
