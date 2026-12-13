use super::*;
use crate::icons::{Icon, Tip, button};

impl Tab {
    pub(super) fn title(&self) -> String {
        self.frame.as_ref().map_or_else(
            || {
                self.host
                    .clone()
                    .unwrap_or_else(|| format!("Thread {}", self.id))
            },
            |f| f.title.clone(),
        )
    }
}
impl Workspace {
    pub(super) fn activate(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            if id != self.active {
                self.leave_tab();
            }
            self.active = id;
            self.selection.clear();
            self.composition = None;
            self.tab_scroll.scroll_to_item(i);
            self.persist();
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }
    pub(super) fn adjacent(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == self.active) {
            let index = (i as isize + step).rem_euclid(self.tabs.len() as isize) as usize;
            self.activate(self.tabs[index].id, w, cx);
        }
    }
    pub(super) fn tab_bar(
        &self,
        c: crate::theme::ChromeColors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let mut strip = div()
            .id("tabs")
            .role(Role::TabList)
            .flex()
            .items_center()
            .gap_2()
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll);
        for (i, tab) in self.tabs.iter().enumerate() {
            let id = tab.id;
            let active = id == self.active;
            let title = tab.title();
            let tip = tab
                .frame
                .as_ref()
                .and_then(|f| {
                    f.messages.iter().find(|m| {
                        m.role == "You"
                            && m.text
                                .starts_with(title.trim_end_matches("...").trim_end_matches('…'))
                    })
                })
                .map_or_else(|| title.clone(), |m| m.text.clone());
            let label = if let Some(host) = &tab.host {
                format!(
                    "{title} · {}",
                    host.strip_prefix("ssh://")
                        .unwrap_or(host)
                        .split('/')
                        .next()
                        .unwrap_or(host)
                        .trim_end_matches(':')
                )
            } else {
                title.clone()
            };
            // Only empty chrome starts a native drag; tab/button mouse-down events
            // must reach GPUI's click tracking unchanged.
            strip = strip.child(
                div()
                    .id(("tab", id))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .aria_label(label.clone())
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into())
                    .h(px(32.))
                    .flex_none()
                    .min_w(px(106.))
                    .max_w(px(230.))
                    .px_2()
                    .gap_2()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .rounded_full()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .text_color(c.muted)
                    .when(active, |d| {
                        d.font_weight(FontWeight::SEMIBOLD).text_color(c.ink)
                    })
                    .hover(|d| d.bg(c.selected.opacity(0.7)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c.muted)
                            .child((i + 1).to_string()),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(label))
                    .when(active, |d| {
                        d.child(
                            button(
                                ("close-tab", id),
                                Icon::Close,
                                "Close tab",
                                "Close tab (⌘W)",
                                c,
                            )
                            .size(px(22.))
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.remove(id);
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.activate(id, w, cx))),
            );
        }
        strip = strip.child(div().h_full().min_w(px(24.)).flex_1().when(
            cfg!(target_os = "macos"),
            |area| {
                area.on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                })
            },
        ));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .w_full()
            .h(px(crate::titlebar::HEIGHT))
            .pl(px(crate::titlebar::leading_inset(window.is_fullscreen())))
            .pr_2()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.border)
            .child(
                control("switcher", "⌘ K")
                    .aria_label("Switch tabs or connect over SSH")
                    .tooltip(move |_, cx| {
                        cx.new(|_| Tip("Switch tabs or connect over SSH (⌘K)".into(), c))
                            .into()
                    })
                    .text_color(c.muted)
                    .mx_1()
                    .on_click(cx.listener(|app, _, w, cx| app.open_switcher(w, cx))),
            )
            .child(strip)
            .child(
                button(
                    "open-folder",
                    Icon::Folder,
                    "Open Folder",
                    "Open Folder (⌘O)",
                    c,
                )
                .on_click(cx.listener(|app, _, window, cx| app.open_folder(window, cx))),
            )
            .child(
                button("new-tab", Icon::Plus, "New thread", "New thread (⌘T)", c)
                    .on_click(cx.listener(|app, _, w, cx| app.new_tab(w, cx))),
            )
            .child(
                button("threads", Icon::Threads, "Threads", "Browse threads", c)
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
            )
            .child(
                button("commands", Icon::Commands, "Commands", "Commands (⌃K)", c)
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Commands))),
            )
    }
}
