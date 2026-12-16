//! One live card above the disclosure for a contiguous run of browser calls.
use super::*;

fn browser_mark() -> Div {
    div()
        .size(px(20.))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0xea4335))
        .relative()
        .child(
            div()
                .absolute()
                .top(px(9.))
                .left_0()
                .w(px(10.))
                .h(px(12.))
                .bg(rgb(0x34a853)),
        )
        .child(
            div()
                .absolute()
                .top(px(7.))
                .left(px(10.))
                .w(px(10.))
                .h(px(14.))
                .bg(rgb(0xfbbc04)),
        )
        .child(
            div()
                .absolute()
                .top(px(5.))
                .left(px(5.))
                .size(px(10.))
                .rounded_full()
                .border_1()
                .border_color(white())
                .bg(rgb(0x4285f4)),
        )
}

fn needs_setup(output: &str) -> bool {
    let text = output.to_ascii_lowercase();
    [
        "no chrome extension",
        "chrome tools are not enabled",
        "needs paired chrome",
        "pair the chrome extension",
        "only the paired chrome extension",
        "could not create a desktop browser tab",
        "\"extensionconnected\":false",
        "\"extensionconnected\": false",
        "chrome extension is not connected",
    ]
    .iter()
    .any(|s| text.contains(s))
}

pub(super) fn card(
    message: &NativeMessage,
    colors: ChromeColors,
    tab: Option<usize>,
    cx: &Context<Workspace>,
) -> Div {
    use ToolTimelineStatus::*;
    let call = message
        .tools
        .iter()
        .rev()
        .find(|c| c.status == Running)
        .unwrap_or(&message.tools[message.tools.len() - 1]);
    let status = match call.status {
        Running => "Using Chrome",
        Completed => "Used Chrome",
        Failed => "Chrome action failed",
    };
    let heading = div()
        .flex()
        .items_center()
        .gap_3()
        .child(browser_mark())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.ink)
                        .child(call.subject.clone()),
                )
                .child(
                    div()
                        .text_color(colors.muted)
                        .text_size(px(typography::SMALL))
                        .child(status),
                ),
        );
    div()
        .w_full()
        .max_w(px(392.))
        .rounded(px(16.))
        .bg(colors.panel)
        .p_3()
        .mb_2()
        .flex()
        .flex_col()
        .gap_2()
        .child(heading)
        .when_some(
            tab.filter(|_| message.tools.iter().any(|t| needs_setup(&t.output))),
            |card, id| {
                card.child(
                    div()
                        .text_color(colors.muted)
                        .text_size(px(typography::SMALL))
                        .child("Need your Chrome tabs? Install or reconnect the Roder extension."),
                )
                .child(
                    crate::workspace::control(
                        SharedString::from(format!("chrome-setup/{}", call.id)),
                        "Set up Chrome",
                    )
                    .bg(colors.selected)
                    .text_color(colors.selected_ink)
                    .text_center()
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.open_chrome_setup(id, true, w, cx)),
                    ),
                )
            },
        )
        .when_some(message.images.last().cloned(), |card, path| {
            card.child(
                div()
                    .id(SharedString::from(format!("chrome-preview/{}", call.id)))
                    .role(Role::Button)
                    .aria_label("Open latest Chrome capture")
                    .cursor_pointer()
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(colors.selected)
                    .child(
                        img(crate::thumbnails::source(path.clone()))
                            .w_full()
                            .h(px(196.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .on_click(move |_, window, cx| crate::images::open(&path, window, cx)),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::needs_setup;
    #[test]
    fn detects_missing_bridge_and_desktop_fallback_but_not_normal_tool_failures() {
        assert!(needs_setup(
            "Could not create a Desktop browser tab: CDP target creation failed"
        ));
        assert!(needs_setup(
            "No Chrome extension or Roder Desktop integrated browser is connected."
        ));
        assert!(needs_setup(
            r#"{"extensionConnected":false,"backend":"desktop-cdp"}"#
        ));
        assert!(!needs_setup("No matching element"));
        assert!(!needs_setup(r#"{"extensionConnected":true}"#));
    }
}
