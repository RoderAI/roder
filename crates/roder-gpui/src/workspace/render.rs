use super::*;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.selection.begin_frame();
        let tab = self.tabs.iter().find(|t| t.id == self.active);
        let remote = tab.and_then(|t| t.host.as_deref()).map(|target| {
            let address = target.strip_prefix("ssh://").unwrap_or(target);
            let host = address
                .split('/')
                .next()
                .unwrap_or(address)
                .trim_end_matches(':');
            let cwd = tab.and_then(|t| t.frame.as_ref()?.remote_workspace.as_deref());
            match cwd.and_then(|s| std::path::Path::new(s).file_name()) {
                Some(dir) => format!("{}  ·  {host}", dir.to_string_lossy()),
                None => host.to_owned(),
            }
        });
        let project = remote.as_deref().unwrap_or(&self.project);
        let colors = crate::theme::ChromeColors::new(tab.and_then(|t| t.frame.as_deref()));
        let field_focused = tab.and_then(|t| t.frame.as_ref()).is_some_and(|f| {
            f.composer_picker() != Some("effort")
                && f.panel.as_ref().is_none_or(|p| p.field.is_some())
        });
        let view = if self.switcher.is_some() {
            crate::motion::fade_in(self.switcher_view(colors, cx), "switcher-enter")
                .into_any_element()
        } else {
            match tab {
                None => {
                    window.remove_window();
                    div().into_any_element()
                }
                Some(t) if t.error.is_some() => div()
                    .p_4()
                    .child(t.error.clone().unwrap_or_default())
                    .when(t.host.is_some(), |d| {
                        let id = t.id;
                        d.child(control("retry-ssh", "Reconnect").on_click(cx.listener(
                            move |app, _, w, cx| {
                                if let Some(t) = app.tabs.iter().find(|t| t.id == id) {
                                    let (host, saved) = (t.host.clone(), t.saved.clone());
                                    app.add(host, saved, w, cx);
                                    app.remove(id);
                                }
                            },
                        )))
                    })
                    .into_any_element(),
                Some(t) => match &t.frame {
                    Some(f) if f.panel.as_ref().is_some_and(|p| !p.confirmation) => {
                        crate::panels::panel(f, &self.focus, cx).into_any_element()
                    }
                    Some(f) if f.palette.is_some() && f.composer_picker().is_none() => {
                        crate::motion::fade_in(
                            crate::palette::panel(f.clone(), &self.scroll, &self.focus, cx),
                            "commands-enter",
                        )
                        .into_any_element()
                    }
                    Some(f) => {
                        let thread = crate::conversation::conversation(
                            f.clone(),
                            &t.chat_scroll,
                            &self.focus,
                            project,
                            self,
                            cx,
                        )
                        .relative();
                        if f.panel.is_some() {
                            thread
                                .child(crate::panels::confirmation(f, cx))
                                .into_any_element()
                        } else if let Some(picker) = f.composer_picker() {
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
                                .child(self.picker(t, f, picker, window, cx))
                                .into_any_element()
                        } else {
                            thread.into_any_element()
                        }
                    }
                    None => div().p_4().child("Opening thread…").into_any_element(),
                },
            }
        };
        let focus = self.focus.clone();
        let entity = cx.entity();
        let input = canvas(
            |_, _, _| {},
            move |bounds, _, w, cx| {
                w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
            },
        )
        .absolute()
        .left(px(18.))
        .bottom(px(70.))
        .w(px(12.))
        .h(px(24.));
        div()
            .id("workspace")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(GROUND))
            .text_color(colors.ink)
            .when(!field_focused && self.switcher.is_none(), |d| {
                d.track_focus(&self.focus)
            })
            .on_action(
                cx.listener(|app, _: &crate::app_menu::OpenFolder, window, cx| {
                    app.open_folder(window, cx);
                }),
            )
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|app, e: &KeyUpEvent, _, _| {
                if app.switcher.is_none()
                    && let Some(event) = input::key(&e.keystroke, KeyEventKind::Release)
                {
                    app.event(event);
                }
            }))
            .child(self.tab_bar(colors, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(view),
            )
            .when(
                self.switcher.is_some()
                    || tab.and_then(|t| t.frame.as_ref()?.composer_picker()) != Some("effort"),
                |d| d.child(input),
            )
    }
}

impl Workspace {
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
                .when(!frame.custom_theme, |d| {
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
                &self.focus,
                cx,
            ))
        };
        crate::motion::fade_in(popup, "composer-picker")
    }
}
