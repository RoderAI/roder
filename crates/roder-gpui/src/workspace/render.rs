use super::*;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.selection.begin_frame();
        let tab = self.tabs.iter().find(|t| t.id == self.active);
        let project = tab.and_then(|t| t.host.as_deref()).unwrap_or(&self.project);
        let colors = crate::theme::ChromeColors::new(tab.and_then(|t| t.frame.as_deref()));
        let field_focused = tab
            .and_then(|t| t.frame.as_ref())
            .is_some_and(|f| f.panel.as_ref().is_none_or(|p| p.field.is_some()));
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
                    Some(f) if f.panel.is_some() => {
                        crate::panels::panel(f, &self.focus, cx).into_any_element()
                    }
                    Some(f) if f.palette.as_ref().is_some_and(|p| p.models_only) => div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(crate::conversation::conversation(
                            f.clone(),
                            &t.chat_scroll,
                            &self.focus,
                            project,
                            self,
                            cx,
                        ))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .occlude()
                                .id("dismiss-models")
                                .on_click(
                                    cx.listener(|app, _, _, _| app.send(NativeInput::CloseModels)),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .occlude()
                                .right_5()
                                .bottom(px(92.))
                                .max_w_full()
                                .w(px(370.))
                                .h(px(320.))
                                .rounded_xl()
                                .overflow_hidden()
                                .shadow_lg()
                                .border_1()
                                .border_color(colors.border)
                                .child(crate::palette::panel(
                                    f.clone(),
                                    &self.scroll,
                                    &self.focus,
                                    cx,
                                ))
                                .with_animation(
                                    "models-enter",
                                    crate::motion::enter(),
                                    |panel, t| {
                                        panel.bottom(px(88. + 4. * t)).opacity(0.72 + 0.28 * t)
                                    },
                                ),
                        )
                        .into_any_element(),
                    Some(f) if f.palette.is_some() => crate::motion::fade_in(
                        crate::palette::panel(f.clone(), &self.scroll, &self.focus, cx),
                        "commands-enter",
                    )
                    .into_any_element(),
                    Some(f) => crate::conversation::conversation(
                        f.clone(),
                        &t.chat_scroll,
                        &self.focus,
                        project,
                        self,
                        cx,
                    )
                    .into_any_element(),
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
            .child(input)
    }
}
