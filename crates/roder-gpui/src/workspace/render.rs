use super::*;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(setup) = &self.setup {
            return self.setup_view(setup, window, cx).into_any_element();
        }
        if let Some(p) = self.projects.iter().find(|p| p.selected == self.active) {
            let ids = if p.zoomed {
                vec![self.active]
            } else {
                p.panes.ids()
            };
            for id in ids {
                self.prepare_transcript(id, window, cx.reduce_motion());
                self.cache_transcript_size(id, cx);
            }
        }
        if !cx.has_active_drag() {
            self.drop_split = None;
        }
        let sidebar = self.sidebar_layout(window, cx);
        let peek = self.peek_layout(window);
        let modal_threads = self.compact_threads();
        if modal_threads && !self.sidebar_focus.is_focused(window) {
            window.focus(&self.sidebar_focus, cx);
        }
        if !self.sidebar_peek.is_open() && (!sidebar.overlay || sidebar.visible == px(0.)) {
            self.mark_visible_reply_read(window);
        }
        let project_id = self.active_project_id();
        let show_git = window.is_window_active()
            && (self.sidebar_visible
                || self.sidebar_peek.is_open()
                || self.tabs.iter().any(|t| {
                    t.id == self.active && t.frame.as_deref().is_some_and(Self::shows_welcome)
                }));
        self.watch_git(show_git.then_some(project_id), cx);
        let current = self.projects.iter().find(|p| p.id == project_id);
        let tab = self.tabs.iter().find(|t| t.id == self.active);
        if self.switcher.is_some()
            || modal_threads
            || self.project_menu.is_some()
            || tab
                .and_then(|t| t.frame.as_ref())
                .is_none_or(|f| f.plan_steps.is_empty() || f.panel.is_some() || f.palette.is_some())
        {
            self.plan_open = false;
        }
        // A new controller has no frame yet. Borrow only the appearance of a
        // sibling, never its composer, focus or transcript.
        let appearance = tab.and_then(|t| t.frame.as_deref()).or_else(|| {
            self.tabs
                .iter()
                .filter(|t| t.project_id == project_id && self.pane_visible(t.id))
                .find_map(|t| t.frame.as_deref())
        });
        let colors = crate::theme::ChromeColors::new(appearance);
        let split = current.is_some_and(|p| p.is_split() && !p.zoomed);
        let ground = rgb(appearance
            .and_then(|f| f.background)
            .map_or(GROUND, |color| crate::theme::color(color, GROUND)));
        let field_focused = tab.and_then(|t| t.frame.as_ref()).is_some_and(|f| {
            f.composer_picker() != Some("effort")
                && f.panel.as_ref().is_none_or(|p| p.field.is_some())
        });
        // The switcher owns the text input handle while open. Keep the
        // underlying fields mounted without registering the same focus twice.
        let view_focus = if self.switcher.is_some() || modal_threads {
            window
                .use_state(cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        } else {
            self.focus.clone()
        };
        let picker = tab.and_then(|tab| {
            let frame = tab.frame.as_ref()?;
            let kind = frame.composer_picker()?;
            Some(
                self.picker(tab, frame, kind, &view_focus, window, cx)
                    .into_any_element(),
            )
        });
        let conversation = if let Some(p) = current {
            self.pane_grid(p, &sidebar, &view_focus, (colors, ground), window, cx)
        } else {
            window.remove_window();
            div()
        };
        let pane = current
            .filter(|_| sidebar.visible > px(0.))
            .map(|p| self.thread_pane(p, &sidebar, colors, cx));
        let mut body = div()
            .relative()
            .occlude()
            .bg(self.titlebar.workspace_fill(ground, split))
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full();
        body = match pane {
            Some(pane) if sidebar.overlay => body
                .child(conversation)
                .child(
                    div()
                        .id("dismiss-threads")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.3))
                        .occlude()
                        .on_click(cx.listener(|app, _, w, cx| {
                            if app.sidebar_visible {
                                app.toggle_sidebar(w, cx);
                            }
                        })),
                )
                .child(pane.absolute().top_0().left_0()),
            Some(pane) => body.child(pane).child(conversation),
            None => body.child(conversation),
        };
        // Composer anchors use absolute window coordinates. Anchor the
        // floating controls to the full body, even when the sidebar slides.
        let body = body
            .when(self.prefix.is_some(), |body| {
                body.child(
                    div()
                        .absolute()
                        .top_2()
                        .left_2()
                        .rounded_lg()
                        .px_3()
                        .py_2()
                        .shadow_md()
                        .bg(colors.panel)
                        .text_size(px(crate::typography::UI))
                        .text_color(colors.ink)
                        .child(crate::input::shortcut(
                            "⌃A   C  New thread    N  Next project    P  Previous",
                            "Ctrl+Shift+A   C  New thread    N  Next project    P  Previous",
                        )),
                )
            })
            .children(picker.filter(|_| !modal_threads))
            .when(self.plan_open, |body| {
                body.child(crate::conversation::objectives::plan(
                    self.active_plan().expect("open plan"),
                    colors,
                    window.viewport_size(),
                    cx,
                ))
            })
            .when_some(current.zip(peek), |body, (project, progress)| {
                self.with_thread_peek(body, project, colors, progress, cx)
            })
            .when(self.switcher.is_some(), |body| {
                let overlay =
                    crate::motion::fade_in(self.switcher_view(colors, cx), "switcher-enter");
                body.child(deferred(overlay).with_priority(1))
            });
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let body = body.children(crate::updates::panel(colors, cx));
        let input = self
            .text_input_handler(cx)
            .absolute()
            .left(px(18.))
            .bottom(px(70.))
            .w(px(12.))
            .h(px(24.));
        let command_held = window.modifiers().secondary(cx);
        div()
            .id("workspace")
            // Capture before a terminal, sidebar, or text field handles the key.
            .capture_key_down(cx.listener(|app, e: &KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                let m = k.modifiers;
                if m.secondary(cx) && !m.shift && !m.alt && !(m.platform && m.control) && k.key == "," {
                    window.prevent_default();
                    cx.stop_propagation();
                    app.open_settings(window, cx);
                    return;
                }
                let rename = if cfg!(target_os = "macos") {
                    m.platform && !m.control && !m.shift
                } else {
                    m.control && m.shift && !m.platform
                };
                if rename && !m.alt && k.key == "r" {
                    window.prevent_default();
                    cx.stop_propagation();
                    app.rename_active(window, cx);
                }
            }))
            .on_modifiers_changed(cx.listener(move |_, event: &ModifiersChangedEvent, _, cx| {
                if event.modifiers.secondary(cx) != command_held {
                    cx.notify();
                }
            }))
            .text_size(px(crate::typography::PRIMARY))
            .size_full()
            .flex()
            .flex_col()
            .text_color(colors.ink)
            .when(
                !field_focused
                    && self.switcher.is_none()
                    && !modal_threads
                    && !tab.is_some_and(Tab::is_terminal),
                |d| d.track_focus(&self.focus),
            )
            .on_action(
                cx.listener(|app, _: &crate::app_menu::OpenFolder, window, cx| {
                    app.open_folder(window, cx);
                }),
            )
            .on_action(cx.listener(|app, _: &crate::app_menu::OpenSettings, window, cx| {
                app.open_settings(window, cx);
            }))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|app, e: &KeyUpEvent, _, _| {
                if app.switcher.is_none()
                    && !app.compact_threads()
                    && let Some(event) = input::key(&e.keystroke, KeyEventKind::Release)
                {
                    app.event(event);
                }
            }))
            .children(self.titlebar.glass_layer(split))
            .child(self.tab_bar(colors, window, cx))
            .child(body)
            .when(
                self.switcher.is_none()
                    && !modal_threads
                    && !tab.is_some_and(Tab::is_terminal)
                    && tab.and_then(|t| t.frame.as_ref()?.composer_picker()) != Some("effort"),
                |d| d.child(input),
            )
            .map(|root| self.project_menu_overlay(root, colors, window, cx))
            .children(crate::titlebar::resize_edges(window))
            .into_any_element()
    }
}

impl Workspace {
    pub(super) fn text_input_handler(
        &self,
        cx: &Context<Self>,
    ) -> impl IntoElement + Styled + use<> {
        let focus = self.focus.clone();
        let entity = cx.entity();
        canvas(
            |_, _, _| {},
            move |bounds, _, w, cx| {
                w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
            },
        )
    }

    pub(crate) fn picker_anchor(
        anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
        open: bool,
    ) -> impl IntoElement {
        canvas(
            move |bounds, window, _| {
                // Popup layout uses the previous frame's measurement. Refresh once
                // when the composer moves, including after a window resize.
                if anchor.replace(bounds) != bounds && open {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn picker(
        &self,
        tab: &Tab,
        frame: &Arc<NativeViewState>,
        kind: &str,
        focus: &FocusHandle,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = crate::theme::ChromeColors::new(Some(frame));

        let size = window.viewport_size();
        let effort = kind == "effort";
        let width = px(if effort { 256. } else { 328. }).min(size.width - px(24.));
        let anchor = self.model_anchor.get();
        let left = anchor.right() - width;
        // An upper pane's trigger can sit near the top of the window.
        // Flip the popover below it when there is more room there.
        let above = anchor.top() - px(crate::titlebar::HEIGHT + 10.);
        let below = size.height - anchor.bottom() - px(10.);
        let flip = above < px(300.) && above < below;
        let available = (if flip { below } else { above } - px(7.)).max(px(0.));
        let popup = div()
            .absolute()
            .occlude()
            .left(left.min(size.width - width - px(12.)).max(px(12.)))
            .when(flip, |d| {
                d.top((anchor.bottom() - px(crate::titlebar::HEIGHT) + px(7.)).max(px(0.)))
            })
            .when(!flip, |d| {
                d.bottom((size.height - anchor.top() + px(7.)).max(px(0.)))
            })
            .w(width)
            .rounded(px(16.))
            .overflow_hidden()
            .shadow_lg()
            .border_1()
            .bg(colors.panel)
            .border_color(colors.border);
        let popup = if effort {
            popup
                .when(!frame.custom_theme(), |d| {
                    d.bg(rgb(0x2c2c2b)).border_color(rgb(0x494947))
                })
                .child(self.effort_view(tab, frame, cx))
        } else {
            let count = frame.palette.as_ref().expect("open picker").entries.len();
            let height = crate::palette::models::height(count, available);
            popup.h(height).child(crate::palette::panel(
                frame.clone(),
                &tab.palette_scroll,
                focus,
                cx,
            ))
        };
        crate::motion::fade_in(popup, "composer-picker")
    }
}
