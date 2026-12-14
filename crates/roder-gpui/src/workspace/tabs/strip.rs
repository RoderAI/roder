use super::*;

impl Workspace {
    pub(super) fn project_strip(
        &self,
        c: ChromeColors,
        window: &mut Window,
        cx: &mut Context<Self>,
        max_width: Pixels,
    ) -> Div {
        // One tab stop for the whole strip. Focus stays on the current project
        // as arrows switch tabs or Shift+arrows move the current tab.
        let state = window.use_state(cx, |_, cx| {
            (
                cx.focus_handle().tab_stop(true),
                std::cell::Cell::new(false),
            )
        });
        let (focus, was_focused) = state.read(cx);
        let focus = focus.clone();
        let focused = focus.is_focused(window);
        if !was_focused.replace(focused) && focused {
            self.reveal_selection();
        }
        let mut strip = div()
            .id("tabs")
            .role(Role::TabList)
            .aria_label("Projects")
            .aria_description(
                "Arrow keys switch projects. Shift and arrows move the active project. Shift F10 opens tab actions.",
            )
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_key_down(cx.listener(move |app, e: &KeyDownEvent, w, cx| {
                let key = &e.keystroke;
                let m = key.modifiers;
                if m.secondary(cx) && matches!(key.key.as_str(), "o" | "q" | "f") {
                    return;
                }
                if app.navigation(key, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                match key.key.as_str() {
                    "f10" if m.shift => {
                        let id = app.active_project_id();
                        if let Some(index) = app.projects.iter().position(|p| p.id == id)
                            && let Some(bounds) = app.tab_scroll.bounds_for_item(index)
                        {
                            // The handle stores child bounds before horizontal scrolling.
                            let anchor = bounds.bottom_left() + app.tab_scroll.offset();
                            app.project_menu = Some(menu::Open::new(id, anchor));
                            cx.notify();
                        }
                    }
                    "left" | "right" => {
                        let step = if key.key == "left" { -1 } else { 1 };
                        if m.shift {
                            app.move_active_project(step, cx);
                        } else {
                            app.adjacent(step, w, cx);
                            w.focus(&focus, cx);
                        }
                    }
                    "tab" if m.shift => w.focus_prev(cx),
                    "tab" => w.focus_next(cx),
                    "escape" | "enter" | "space" => w.focus(&app.focus, cx),
                    _ => {}
                }
                // Never submit, queue or edit a prompt from the title bar.
                w.prevent_default();
                cx.stop_propagation();
            }))
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(crate::titlebar::GROUP_HEIGHT))
            .px(px(2.))
            .rounded_full()
            .bg(self.titlebar.track_fill(appearance::track(c)))
            .shadow(vec![BoxShadow::new(px(0.), px(1.), black().opacity(0.10)).blur_radius(px(2.)).inset()])
            .flex_initial()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .on_drag_move(
                cx.listener(|app, e: &DragMoveEvent<MovingProject>, window, _| {
                    let cursor = e.event.position;
                    if !e.bounds.contains(&cursor) {
                        return;
                    }
                    let scroll = &app.tab_scroll;
                    let mut offset = scroll.offset();
                    let edge = px(28.).min(e.bounds.size.width / 3.);
                    let left = (e.bounds.left() + edge - cursor.x).max(px(0.));
                    let right = (cursor.x - e.bounds.right() + edge).max(px(0.));
                    let x =
                        (offset.x + (left - right) * 0.55).clamp(-scroll.max_offset().x, px(0.));
                    if x != offset.x {
                        offset.x = x;
                        scroll.set_offset(offset);
                        window.refresh();
                    }
                }),
            );
        let active_id = self.active_project_id();
        let style = StripStyle {
            active_id,
            focused,
            max_width,
            show_shortcuts: window.modifiers().secondary(cx) || focused,
            colors: c,
            surface: appearance::Surface::new(c, self.project_color(active_id)),
        };
        for index in 0..self.projects.len() {
            strip = strip.child(self.project_tab(index, &style, cx));
        }
        // Only the space outside interactive controls starts a native window
        // drag. A project dragged into that space moves to the end of the row.
        div()
            .flex()
            .items_center()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(strip)
            .child(
                div()
                    .h_full()
                    .min_w(px(24.))
                    .flex_1()
                    .on_drop(cx.listener(|app, dragged: &MovingProject, _, cx| {
                        if let Some(last) = app.projects.last()
                            && last.id != dragged.0
                        {
                            app.move_project(dragged.0, last.id, cx);
                        }
                    }))
                    .map(|area| crate::titlebar::drag_area(area, window))
                    .when(cfg!(target_os = "macos"), |area| {
                        area.on_mouse_down(MouseButton::Left, |event, window, _| {
                            if event.click_count == 2 {
                                window.titlebar_double_click();
                            } else {
                                window.start_window_move();
                            }
                        })
                    }),
            )
    }
}
