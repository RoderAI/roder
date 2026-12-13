use crate::{
    theme,
    workspace::{Workspace, control},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeViewState};
use std::sync::Arc;

pub fn panel(
    frame: Arc<NativeViewState>,
    scroll: &UniformListScrollHandle,
    focus: &FocusHandle,
    cx: &Context<Workspace>,
) -> Div {
    let colors = theme::ChromeColors::new(Some(&frame));
    let palette = frame.palette.as_ref().expect("open palette");
    let picker = palette.picker;
    let empty_message = palette.empty_message;
    let (placeholder, dismiss) = match picker {
        Some("models") => ("Search models", "Close models"),
        Some("modes") => ("Search permissions", "Close permissions"),
        _ => ("Search commands and threads", "Close commands"),
    };
    let accent = rgb(theme::color(frame.accent, 0xf38ace));
    let mut filters = div()
        .id("sources")
        .w(px(174.))
        .flex_none()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1()
        .p_2();
    for (i, entry) in std::iter::once((None, "All commands"))
        .chain(
            palette
                .sources
                .iter()
                .map(|(id, label)| (Some(id.clone()), label.as_str())),
        )
        .enumerate()
    {
        let (id, label) = entry;
        filters = filters.child(
            control(("source", i), label.to_owned())
                .text_color(colors.muted)
                .when(palette.filter == id, |d| {
                    d.font_weight(FontWeight::SEMIBOLD).text_color(colors.ink)
                })
                .on_click(
                    cx.listener(move |app, _, _, _| app.send(NativeInput::Filter(id.clone()))),
                ),
        );
    }
    let query = if palette.query.is_empty() {
        placeholder.into()
    } else {
        palette.query.clone()
    };
    let typed_query = palette.query.clone();
    let count = palette.entries.len();
    let list = uniform_list(
        "results",
        count,
        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            let p = frame.palette.as_ref().expect("palette snapshot");
            range
                .map(|i| {
                    let (source, item) = &p.entries[i];
                    let source = source.clone();
                    let id = item.id.clone();
                    div()
                        .id(("result", i))
                        .role(Role::Button)
                        .aria_label(item.title.clone())
                        .w_full()
                        .h(px(50.))
                        .px_3()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .rounded_md()
                        .border_1()
                        .border_color(transparent_black())
                        .when(p.selected == i, |d| {
                            d.bg(colors.selected)
                                .text_color(colors.selected_ink)
                                .border_color(accent.opacity(0.8))
                        })
                        .hover(|d| d.bg(rgba(0x88888830)))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(14.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(item.title.clone()),
                                )
                                .when(p.checked.contains(&i), |d| {
                                    d.font_weight(FontWeight::SEMIBOLD).child("✓")
                                }),
                        )
                        .when_some(item.subtitle.clone(), |d, s| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(if p.selected == i {
                                        colors.selected_ink
                                    } else {
                                        colors.muted
                                    })
                                    .child(s),
                            )
                        })
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send(NativeInput::Select {
                                source: source.clone(),
                                id: id.clone(),
                            })
                        }))
                })
                .collect()
        }),
    )
    .track_scroll(scroll)
    .flex_1();
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(colors.panel)
        .p_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(colors.border)
                .pb_2()
                .child(
                    div()
                        .id("command-search")
                        .track_focus(focus)
                        .role(Role::TextInput)
                        .aria_label(placeholder)
                        .aria_value(typed_query)
                        .flex_1()
                        .text_size(px(16.))
                        .text_color(colors.ink)
                        .child(query),
                )
                .child(
                    control("dismiss", "Esc")
                        .aria_label(dismiss)
                        .on_click(cx.listener(|app, _, _, _| {
                            app.event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)))
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_2()
                .pt_2()
                .when(picker.is_none(), |d| d.child(filters))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(list)
                        .when(count == 0, |d| d.child(empty_message)),
                ),
        )
}
