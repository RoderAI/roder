use crate::conversation::{key, label};
use crate::{
    theme,
    workspace::{Workspace, control},
};
use crossterm::event::{KeyCode, KeyModifiers};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeViewState};
pub fn panel(s: &NativeViewState, focus: &FocusHandle, cx: &Context<Workspace>) -> Div {
    let colors = theme::ChromeColors::new(Some(s));
    let p = s.panel.as_ref().expect("active panel");
    let mut body = div()
        .id("panel")
        .overflow_y_scroll()
        .flex_1()
        .p_5()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    label("panel-title", p.title.clone())
                        .flex_1()
                        .text_size(px(20.)),
                )
                .child(control("back", "Back").on_click(
                    cx.listener(|app, _, _, _| app.event(key(KeyCode::Esc, KeyModifiers::NONE))),
                )),
        );
    if !p.description.is_empty() {
        body = body.child(label("description", p.description.clone()));
    }
    if let Some((name, value)) = &p.field {
        body = body.child(
            div()
                .id("panel-input")
                .track_focus(focus)
                .role(Role::TextInput)
                .aria_label(name.clone())
                .aria_value(value.clone())
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .cursor_text()
                .font_family("monospace")
                .text_color(if value.is_empty() {
                    colors.muted
                } else {
                    colors.ink
                })
                .child(if value.is_empty() {
                    name.clone()
                } else {
                    value.clone()
                }),
        );
    }
    for (i, opt) in p.options.iter().enumerate() {
        let request_id = p.request_id.clone();
        let title = p.title.clone();
        let name = opt.label.clone();
        body = body.child(
            control(("option", i), name.clone())
                .when(i == p.selected, |d| {
                    d.bg(colors.selected).text_color(colors.selected_ink)
                })
                .when(opt.enabled, |d| {
                    d.on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::PanelAction {
                            request_id: request_id.clone(),
                            title: title.clone(),
                            index: i,
                            label: name.clone(),
                        })
                    }))
                }),
        );
    }
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .bg(colors.panel)
        .text_color(colors.ink)
        .child(body)
}
