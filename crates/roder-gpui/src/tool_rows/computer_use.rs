//! Offer setup beside a desktop action that macOS privacy settings blocked.
use super::*;

fn needs_setup(call: &NativeToolCall) -> bool {
    call.status == ToolTimelineStatus::Failed && missing_grant(&call.output)
}

fn missing_grant(output: &str) -> bool {
    output.contains("Built-in CUA is missing")
}

pub(super) fn prompt(
    calls: &[NativeToolCall],
    colors: ChromeColors,
    tab: Option<usize>,
    cx: &Context<Workspace>,
) -> Option<Div> {
    let id = tab?;
    let call = calls.iter().find(|call| needs_setup(call))?;
    Some(
        div()
            .py_1()
            .pl(px(21.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                crate::workspace::control_base(
                    SharedString::from(format!("computer-use-setup/{}", call.id)),
                    "Set up computer use",
                )
                .bg(colors.selected)
                .text_color(colors.selected_ink)
                .hover(|d| d.opacity(0.85))
                .on_click(cx.listener(move |app, _, w, cx| app.open_computer_use(id, w, cx))),
            )
            .child(
                div()
                    .text_color(colors.muted)
                    .text_size(px(typography::SMALL))
                    .child("macOS is blocking access to your screen or apps."),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::missing_grant;

    #[test]
    fn only_a_missing_mac_grant_offers_setup() {
        assert!(missing_grant(
            r#"{"errors":["Built-in CUA is missing Screen Recording. Window titles"]}"#
        ));
        assert!(!missing_grant(
            "Cua timed out; input may still be finishing."
        ));
        assert!(!missing_grant("Window not found"));
    }
}
