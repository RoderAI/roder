use super::*;

impl Workspace {
    pub(super) fn sidebar(
        &self,
        colors: crate::theme::ChromeColors,
        narrow: bool,
        cx: &Context<Self>,
    ) -> Div {
        let mut tabs = div()
            .id("tabs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        for tab in &self.tabs {
            let id = tab.id;
            let title = tab
                .frame
                .as_ref()
                .map_or_else(|| format!("Thread {id}"), |f| f.title.clone());
            tabs = tabs.child(
                control(("tab", id), title)
                    .role(Role::Tab)
                    .truncate()
                    .aria_selected(id == self.active)
                    .when(id == self.active, |d| {
                        d.bg(colors.selected).text_color(colors.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.selection.clear();
                        app.composition = None;
                        app.active = id;
                        app.persist();
                        w.focus(&app.focus, cx);
                        cx.notify();
                    })),
            );
        }
        div()
            .w(px(if narrow { 146. } else { 212. }))
            .h_full()
            .p_3()
            .gap_1()
            .flex()
            .flex_col()
            .flex_none()
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.border.opacity(0.5))
            .child(
                div()
                    .px_2()
                    .py_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Roder Flash"),
            )
            .child(
                control("new-tab", "＋  New thread")
                    .aria_label("New thread")
                    .on_click(cx.listener(|app, _, w, cx| app.add(None, w, cx))),
            )
            .child(
                control("threads", "Threads")
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
            )
            .child(
                control("commands", "Commands")
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Commands))),
            )
            .child(
                control("workspace-folder", self.project.clone())
                    .aria_label("Open workspace folder")
                    .mt_4()
                    .text_color(colors.muted)
                    .truncate()
                    .on_click(cx.listener(|app, _, _, cx| app.open_folder(cx))),
            )
            .child(tabs)
            .child(
                control("close", "Close tab")
                    .text_color(colors.muted)
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.remove(app.active);
                        cx.notify();
                    })),
            )
    }
}
