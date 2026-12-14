use super::*;
use crate::{icons::Icon, selection::Selection, theme::ChromeColors};
use roder_tui::NativeMessage;

// Selection and rendering must agree on block indices and copied separators.
pub(crate) fn parts(body: &str) -> [(&str, &str); 3] {
    let (title, details) = body.split_once(": ").unwrap_or((body, ""));
    let (tokens, elapsed) = if title == "Context compacted" {
        details.rsplit_once(" · ").unwrap_or_else(|| {
            if details.ends_with('s') && !details.contains(' ') {
                ("", details)
            } else {
                (details, "")
            }
        })
    } else {
        (details, "")
    };
    [
        (title, "\n"),
        (tokens, ": "),
        (elapsed, if tokens.is_empty() { ": " } else { " · " }),
    ]
}

pub(super) fn row(
    index: usize,
    message: &NativeMessage,
    selection: &Selection,
    colors: ChromeColors,
    accent: Rgba,
    cx: &mut Context<Workspace>,
) -> Div {
    let fields = parts(&message.text);
    let icon = if message.role == "Compacting" {
        Icon::Refresh
    } else if fields[0].0 == "Context compacted" {
        Icon::Compact
    } else {
        Icon::Info
    };
    let text = |part: usize| {
        let body = fields[part].0;
        let id = (index, part);
        let text = StyledText::new(body.to_owned()).with_highlights(selection.highlights(
            id,
            body,
            vec![],
            accent,
        ));
        crate::selection::selectable(div(), id, body.len(), text.layout().clone(), cx)
            .min_w_0()
            .child(text)
    };
    let rule = || div().flex_1().min_w_0().h(px(1.)).bg(colors.border);
    let summary = div()
        .id(("compaction", index))
        .role(Role::Status)
        .aria_label(message.text.clone())
        .flex()
        .flex_wrap()
        .justify_center()
        .items_center()
        .min_w_0()
        .gap_x(px(10.))
        .gap_y(px(3.))
        .text_size(px(typography::UI))
        .line_height(px(18.))
        .text_color(colors.muted)
        .child(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .child(icon.draw(colors.muted).size(px(15.)).flex_none())
                .child(
                    text(0)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.ink.opacity(0.84)),
                ),
        )
        .when(!fields[1].0.is_empty(), |d| d.child(text(1)))
        .when(!fields[2].0.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .flex_none()
                    .child(Icon::Clock.draw(colors.muted).size(px(13.)))
                    .child(text(2)),
            )
        });
    div()
        .w_full()
        .flex()
        .items_center()
        .px(px(12.))
        .py(px(7.))
        .gap(px(8.))
        .child(rule())
        .child(summary)
        .child(rule())
}

#[cfg(test)]
mod tests {
    use super::parts;
    #[test]
    fn status_fields_preserve_optional_metrics_and_reasons() {
        let full = parts("Context compacted: ~336K → ~24K tokens · 46s");
        assert_eq!(full[1].0, "~336K → ~24K tokens");
        assert_eq!(full[2], ("46s", " · "));
        assert_eq!(parts("Context compacted: 320ms")[2], ("320ms", ": "));
        assert_eq!(parts("Context compacted: ~24K tokens")[2].0, "");
        assert_eq!(
            parts("Context compaction skipped: wait · retry")[1].0,
            "wait · retry"
        );
        assert_eq!(parts("Context compacted")[1].0, "");
    }
}
