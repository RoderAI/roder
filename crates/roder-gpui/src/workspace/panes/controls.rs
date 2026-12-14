use super::*;
use crate::icons::{Icon, Tip};
use crate::theme::ChromeColors;

fn action(
    icon: Icon,
    label: &'static str,
    shortcut: &'static str,
    keys: &'static str,
    c: ChromeColors,
) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .aria_keyshortcuts(keys)
        .size(px(26.))
        .rounded(px(7.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(move |_, cx| cx.new(|_| Tip(format!("{label}   {shortcut}"), c)).into())
        .hover(move |d| d.bg(c.ink.opacity(0.10)))
        .active(move |d| d.bg(c.ink.opacity(0.16)))
        .child(icon.draw(c.ink).size(px(15.)))
}

impl Workspace {
    pub(in crate::workspace) fn split_buttons(&self, c: ChromeColors, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .flex_none()
            .child(
                action(Icon::SplitRight, "Split Right", "⌘D", "Meta+D", c)
                    .on_click(cx.listener(|app, _, w, cx| app.split_pane(Split::Right, w, cx))),
            )
            .child(
                action(Icon::SplitDown, "Split Down", "⇧⌘D", "Meta+Shift+D", c)
                    .on_click(cx.listener(|app, _, w, cx| app.split_pane(Split::Down, w, cx))),
            )
    }

    pub(super) fn pane_header(
        &self,
        tab: &Tab,
        zoomed: bool,
        peek: bool,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let id = tab.id;
        let active = id == self.active;
        let ink = if active { c.ink } else { c.muted };
        let controls = ChromeColors { ink, ..c };
        let (zoom, label) = if zoomed {
            (Icon::Restore, "Restore Panes")
        } else {
            (Icon::Expand, "Zoom Pane")
        };
        let title = tab.title();
        let running = tab.frame.as_ref().is_some_and(|f| f.working);
        div()
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .h(px(super::render::HEADER))
            .pl(px(if peek { 38. } else { 10. }))
            .pr(px(4.))
            .text_color(ink)
            .text_size(px(crate::typography::UI))
            .bg(if active {
                c.panel.blend(c.ink.opacity(0.045))
            } else {
                c.panel
            })
            .when(!zoomed, |d| {
                d.child(
                    div()
                        .id("move-pane")
                        .role(Role::Button)
                        .aria_label(format!("Drag to swap panes · {title}"))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            // A quick click can finish before the drag overlay mounts.
                            app.moving_pane = None;
                            app.focus_composer(id, w, cx);
                            cx.notify();
                        }))
                        .size(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_grab()
                        .hover(move |d| d.bg(c.ink.opacity(0.10)))
                        .tooltip(move |_, cx| {
                            cx.new(|_| Tip("Drag onto another pane to swap".into(), c))
                                .into()
                        })
                        .child(Icon::Grip.draw(ink).size(px(14.)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                                app.focus_composer(id, w, cx);
                                app.moving_pane = Some(event.position);
                                cx.notify();
                            }),
                        ),
                )
            })
            .when(running || zoomed, |d| {
                d.child(
                    if running {
                        Icon::Bolt
                    } else {
                        Icon::Conversation
                    }
                    .draw(ink)
                    .size(px(14.)),
                )
            })
            .child(
                div()
                    .id("pane-title")
                    .mx(px(7.))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(title.clone())
                    .tooltip(move |_, cx| cx.new(|_| Tip(title.clone(), c)).into())
                    .on_click(cx.listener(|app, event: &ClickEvent, w, cx| {
                        if event.click_count() == 2 {
                            app.zoom_pane(w, cx);
                        }
                    })),
            )
            .child(self.split_buttons(controls, cx))
            .child(
                action(zoom, label, "⇧⌘Return", "Meta+Shift+Enter", controls)
                    .on_click(cx.listener(|app, _, w, cx| app.zoom_pane(w, cx))),
            )
            .child(
                action(Icon::Close, "Close Pane", "⌘W", "Meta+W", controls).on_click(cx.listener(
                    move |app, _, w, cx| {
                        app.remove(id);
                        w.focus(&app.focus, cx);
                        cx.notify();
                    },
                )),
            )
    }
}
