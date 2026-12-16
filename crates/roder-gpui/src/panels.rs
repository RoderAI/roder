use crate::conversation::{key, label};
use crate::typography;
use crate::{
    theme,
    workspace::{Workspace, control},
};
use crossterm::event::{KeyCode, KeyModifiers};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativePanel, NativeViewState};

fn option(p: &NativePanel, i: usize, cx: &Context<Workspace>) -> Stateful<Div> {
    let opt = &p.options[i];
    let request_id = p.request_id.clone();
    let title = p.title.clone();
    let name = opt.label.clone();
    control(("option", i), name.clone())
        .when(!opt.description.is_empty(), |d| {
            d.flex().flex_col().gap_1().items_start().child(
                div()
                    .text_size(px(typography::UI))
                    .font_weight(FontWeight::NORMAL)
                    .opacity(0.75)
                    .child(opt.description.clone()),
            )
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
        })
}

pub fn confirmation(s: &NativeViewState, cx: &Context<Workspace>) -> Div {
    let colors = theme::ChromeColors::new(Some(s));
    let p = s.panel.as_ref().expect("confirmation panel");
    let actions = div()
        .flex()
        .flex_none()
        .flex_wrap()
        .justify_end()
        .gap_2()
        .children((0..p.options.len()).map(|i| {
            option(p, i, cx)
                .px_4()
                .py_2()
                .border_1()
                .border_color(colors.border)
                .when(i == p.selected, |d| {
                    d.bg(colors.selected)
                        .text_color(colors.selected_ink)
                        .border_color(colors.ink)
                        .font_weight(FontWeight::SEMIBOLD)
                })
        }));
    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(black().opacity(0.42))
        .flex()
        .justify_center()
        .items_center()
        .p_4()
        .child(
            div()
                .id("confirmation")
                .role(Role::AlertDialog)
                .aria_label(p.title.clone())
                .w(px(420.))
                .max_w_full()
                .max_h_full()
                .flex()
                .flex_col()
                .gap_3()
                .p_5()
                .rounded_xl()
                .shadow_lg()
                .border_1()
                .border_color(colors.border)
                .bg(colors.panel)
                .text_color(colors.ink)
                .child(
                    div()
                        .id("confirmation-copy")
                        .overflow_y_scroll()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            label("confirmation-title", p.title.clone())
                                .flex_none()
                                .text_size(px(typography::TITLE))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            label("confirmation-detail", p.description.clone())
                                .flex_none()
                                .text_size(px(typography::PRIMARY))
                                .text_color(colors.muted),
                        ),
                )
                .child(actions),
        )
}

pub fn panel(s: &NativeViewState, focus: &FocusHandle, cx: &Context<Workspace>) -> Div {
    let colors = theme::ChromeColors::new(Some(s));
    let p = s.panel.as_ref().expect("active panel");
    let mut body = div()
        .id("panel")
        .overflow_y_scroll()
        .when(p.question_progress.is_none(), |d| d.flex_1().p_5())
        .when(p.question_progress.is_some(), |d| d.max_h(px(318.)).p_3())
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
                        .text_size(px(if p.question_progress.is_some() {
                            typography::PRIMARY
                        } else {
                            typography::TITLE
                        }))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .when(p.question_progress.is_none(), |d| {
                    d.child(control("back", "Back").on_click(
                        cx.listener(|app, _, _, _| {
                            app.event(key(KeyCode::Esc, KeyModifiers::NONE))
                        }),
                    ))
                }),
        );
    if let Some((current, total)) = p.question_progress
        && let Some(request_id) = &p.request_id
    {
        let navigate = |id, title: &'static str, skip_remaining| {
            let request_id = request_id.clone();
            control(id, title).on_click(cx.listener(move |app, _, _, _| {
                app.send(NativeInput::NavigateQuestion {
                    request_id: request_id.clone(),
                    skip_remaining,
                });
            }))
        };
        body = body.child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(typography::UI))
                        .text_color(colors.muted)
                        .child(format!("Question {current} of {total}")),
                )
                .when(current > 1, |d| {
                    d.child(navigate("previous", "Previous", false))
                })
                .child(navigate(
                    "skip",
                    if current == total {
                        "Skip question"
                    } else {
                        "Skip remaining"
                    },
                    true,
                )),
        );
    }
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
                .font_family(crate::markdown::MONO)
                .text_size(px(typography::CODE))
                .line_height(px(typography::CODE_LINE))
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
    for i in 0..p.options.len() {
        body = body.child(option(p, i, cx).when(i == p.selected, |d| {
            d.bg(colors.selected)
                .text_color(colors.selected_ink)
                .font_weight(FontWeight::SEMIBOLD)
        }));
    }
    div()
        .flex()
        .flex_col()
        .when(p.question_progress.is_none(), |d| d.flex_1())
        .when(p.question_progress.is_some(), |d| {
            d.w_full().rounded(px(16.)).overflow_hidden()
        })
        .min_h_0()
        .bg(colors.panel)
        .text_color(colors.ink)
        .child(body)
}
