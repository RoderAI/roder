use super::*;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_transcript();
        let sidebar = self.sidebar_layout(window, cx);
        let modal_threads = self.compact_threads();
        if modal_threads && !self.sidebar_focus.is_focused(window) {
            window.focus(&self.sidebar_focus, cx);
        }
        if !self.sidebar_peek.is_open() && (!sidebar.overlay || sidebar.visible == px(0.)) {
            self.mark_visible_reply_read(window);
        }
        let project_id = self.active_project_id();
        let current = self.projects.iter().find(|p| p.id == project_id);
        let tab = self.tabs.iter().find(|t| t.id == self.active);
        let mut picker = None;
        let colors = crate::theme::ChromeColors::new(tab.and_then(|t| t.frame.as_deref()));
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
        let view = match tab {
            None => {
                window.remove_window();
                div().into_any_element()
            }
            Some(t) if t.error.is_some() => div()
                .p_4()
                .child(t.error.clone().unwrap_or_default())
                .map(|d| {
                    let id = t.id;
                    d.child(control("retry-ssh", "Reconnect").on_click(cx.listener(
                        move |app, _, w, cx| {
                            if let Some(t) = app.tabs.iter().find(|t| t.id == id) {
                                let (project, saved) = (t.project_id, t.saved.clone());
                                app.add(project, saved, w, cx);
                                app.remove(id);
                            }
                        },
                    )))
                })
                .into_any_element(),
            Some(t) => match &t.frame {
                Some(f) if f.panel.as_ref().is_some_and(|p| !p.confirmation) => {
                    crate::panels::panel(f, &view_focus, cx).into_any_element()
                }
                Some(f) if f.palette.is_some() && f.composer_picker().is_none() => {
                    crate::motion::fade_in(
                        crate::palette::panel(f.clone(), &self.scroll, &view_focus, cx),
                        "commands-enter",
                    )
                    .into_any_element()
                }
                Some(f) => {
                    let thread = crate::conversation::conversation(
                        f.clone(),
                        crate::conversation::Viewport {
                            scroll: &t.chat_scroll,
                            history: &t.history,
                            width: window.viewport_size().width
                                - if sidebar.overlay {
                                    px(0.)
                                } else {
                                    sidebar.visible
                                },
                        },
                        &view_focus,
                        self,
                        window,
                        cx,
                    )
                    .relative();
                    if f.panel.is_some() {
                        thread
                            .child(crate::panels::confirmation(f, cx))
                            .into_any_element()
                    } else if let Some(picker_kind) = f.composer_picker() {
                        picker = Some(
                            self.picker(t, f, picker_kind, &view_focus, window, cx)
                                .into_any_element(),
                        );
                        thread
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .id("dismiss-picker")
                                    .on_click(cx.listener(|app, _, _, _| {
                                        app.send(NativeInput::ClosePicker)
                                    })),
                            )
                            .into_any_element()
                    } else {
                        thread.into_any_element()
                    }
                }
                None => div().p_4().child("Opening thread…").into_any_element(),
            },
        };
        let pane = current
            .filter(|_| sidebar.visible > px(0.))
            .map(|p| self.thread_pane(p, &sidebar, colors, cx));
        let mut body = div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full();
        let conversation = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .child(view);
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
            .when_some(current, |body, project| {
                self.with_thread_peek(body, project, colors, cx)
            })
            .when(self.switcher.is_some(), |body| {
                let overlay =
                    crate::motion::fade_in(self.switcher_view(colors, cx), "switcher-enter");
                body.child(deferred(overlay).with_priority(1))
            });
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
            .on_modifiers_changed(cx.listener(move |_, event: &ModifiersChangedEvent, _, cx| {
                if event.modifiers.secondary(cx) != command_held {
                    cx.notify();
                }
            }))
            .text_size(px(crate::typography::PRIMARY))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(tab
                .and_then(|t| t.frame.as_ref()?.background)
                .map_or(GROUND, |color| crate::theme::color(color, GROUND))))
            .text_color(colors.ink)
            .when(
                !field_focused && self.switcher.is_none() && !modal_threads,
                |d| d.track_focus(&self.focus),
            )
            .on_action(
                cx.listener(|app, _: &crate::app_menu::OpenFolder, window, cx| {
                    app.open_folder(window, cx);
                }),
            )
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|app, e: &KeyUpEvent, _, _| {
                if app.switcher.is_none()
                    && !app.compact_threads()
                    && let Some(event) = input::key(&e.keystroke, KeyEventKind::Release)
                {
                    app.event(event);
                }
            }))
            .child(self.tab_bar(colors, window, cx))
            .child(body)
            .when(
                self.switcher.is_none()
                    && !modal_threads
                    && tab.and_then(|t| t.frame.as_ref()?.composer_picker()) != Some("effort"),
                |d| d.child(input),
            )
            .map(|root| self.project_menu_overlay(root, colors, cx))
            .children(crate::titlebar::resize_edges(window))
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

    pub(crate) fn policy_anchor(&self, frame: &NativeViewState) -> impl IntoElement + use<> {
        Self::picker_anchor(
            self.policy_anchor.clone(),
            frame.composer_picker() == Some("modes"),
        )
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
        let modes = kind == "modes";
        let width = px(match kind {
            "effort" => 256.,
            "models" => 328.,
            _ => 370.,
        })
        .min(size.width - px(24.));
        let anchor = if modes {
            self.policy_anchor.get()
        } else {
            self.model_anchor.get()
        };
        let left = if modes {
            anchor.left()
        } else {
            anchor.right() - width
        };
        let bottom = (size.height - anchor.top() + px(7.))
            .max(px(0.))
            .min(size.height * 0.5);
        let popup = div()
            .absolute()
            .occlude()
            .left(left.min(size.width - width - px(12.)).max(px(12.)))
            .bottom(bottom)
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
            let available = size.height - bottom - px(crate::titlebar::HEIGHT + 10.);
            let height = if modes {
                px(274.).min(available)
            } else {
                let count = frame.palette.as_ref().expect("open picker").entries.len();
                crate::palette::models::height(count, available)
            };
            popup.h(height).child(crate::palette::panel(
                frame.clone(),
                &self.scroll,
                focus,
                cx,
            ))
        };
        crate::motion::fade_in(popup, "composer-picker")
    }
}
