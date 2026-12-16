pub(crate) mod models;

use crate::typography;
use crate::{
    icons::Icon,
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
    let model_list = palette.filter.as_deref() == Some("models");
    let (placeholder, dismiss) = match picker {
        None if model_list => ("Search models", "Close commands"),
        None if palette.filter.as_deref() == Some("settings") => {
            ("Search settings", "Close settings")
        }
        None if palette.filter.as_deref() == Some("accounts") => {
            ("Search accounts", "Close commands")
        }
        Some("models") => ("Search models", "Close models"),
        _ => ("Search commands and threads", "Close commands"),
    };

    let mut filters = div()
        .id("sources")
        .w(px(166.))
        .max_w(relative(0.4))
        .border_r_1()
        .border_color(colors.border)
        .flex_none()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.))
        .pr_2();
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
            div()
                .id(("source", i))
                .role(Role::Button)
                .aria_label(label.to_owned())
                .aria_selected(palette.filter == id)
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(29.))
                .flex_none()
                .cursor_pointer()
                .rounded_md()
                .text_size(px(typography::UI))
                .text_color(colors.muted)
                .hover(|d| d.bg(colors.ink.opacity(0.055)))
                .when(palette.filter == id, |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.ink)
                        .bg(colors.ink.opacity(0.07))
                })
                .child(
                    source_icon(id.as_deref().unwrap_or("all"))
                        .draw(if palette.filter == id {
                            colors.ink
                        } else {
                            colors.muted
                        })
                        .size(px(15.))
                        .flex_none(),
                )
                .child(div().min_w_0().truncate().child(label.to_owned()))
                .on_click(
                    cx.listener(move |app, _, _, _| app.send(NativeInput::Filter(id.clone()))),
                ),
        );
    }
    let show_placeholder = palette.query.is_empty();
    let query = if show_placeholder {
        placeholder.into()
    } else {
        palette.query.clone()
    };
    let typed_query = palette.query.clone();
    let selected = palette.query_selected;
    let count = palette.entries.len();
    let models = picker == Some("models");
    let qualifiers = model_list.then(|| models::qualifiers(&palette.entries));
    let list = uniform_list(
        "results",
        count,
        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            let p = frame.palette.as_ref().expect("palette snapshot");
            range
                .map(|i| {
                    let (source, item) = &p.entries[i];
                    let icon = source_icon(source);
                    let account = source == "accounts";
                    let mark = match item.id.as_str() {
                        "backend:codex" | "login:codex" => models::logo("roder:codex:gpt", ""),
                        "login:supergrok" => models::logo("roder:supergrok:grok", ""),
                        "login:kimi-code" => models::logo("roder:kimi:kimi", ""),
                        _ if source == "models" => models::logo(&item.id, &item.title),
                        _ => None,
                    };
                    let source = source.clone();
                    let id = item.id.clone();
                    let row = div()
                        .id(("result", i))
                        .role(Role::Button)
                        .aria_label(item.title.clone())
                        .w_full()
                        .flex()
                        .rounded_md()
                        .border_1()
                        .border_color(transparent_black())
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send(NativeInput::Select {
                                source: source.clone(),
                                id: id.clone(),
                            })
                        }));
                    let current = p.checked.contains(&i);
                    if let Some(labels) = &qualifiers {
                        return models::row(
                            row,
                            item,
                            labels[i].as_deref(),
                            p.selected == i,
                            current,
                            colors,
                        );
                    }
                    let focused = p.selected == i;
                    let ink = if focused {
                        colors.selected_ink
                    } else {
                        colors.ink
                    };
                    let muted = if focused {
                        ink.opacity(0.76)
                    } else {
                        colors.muted
                    };
                    let glyph = mark.map_or_else(
                        || icon.draw(muted),
                        |bytes| svg().data(bytes).text_color(ink),
                    );
                    row.h(px(46.))
                        .px_3()
                        .items_center()
                        .gap_3()
                        .text_color(ink)
                        .when(focused, |d| {
                            d.bg(colors.selected).border_color(ink.opacity(0.22))
                        })
                        .when(!focused, |d| d.hover(|d| d.bg(ink.opacity(0.06))))
                        .child(glyph.size(px(17.)).flex_none())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .justify_center()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(typography::PRIMARY))
                                        .when(current || focused, |d| {
                                            d.font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .child(item.title.clone()),
                                )
                                .when_some(item.subtitle.clone(), |d, s| {
                                    d.child(
                                        div()
                                            .truncate()
                                            .text_size(px(typography::SMALL))
                                            .text_color(muted)
                                            .child(s),
                                    )
                                }),
                        )
                        .when(current, |d| d.child(Icon::Check.draw(ink)))
                        .when(account && !current, |d| {
                            d.child(Icon::ChevronRight.draw(muted))
                        })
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
        .when(!models, |d| d.bg(colors.panel).p_3())
        .when(models, |d| d.p(px(models::INSET)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(colors.border)
                .when(!models, |d| {
                    d.pb_2().pl_2().child(Icon::Search.draw(colors.muted))
                })
                .when(models, |d| {
                    d.h(px(models::HEADER))
                        .flex_none()
                        .pl(px(10.))
                        .pb(px(models::GAP))
                        .child(Icon::Search.draw(colors.muted))
                })
                .child(
                    div()
                        .id("command-search")
                        .track_focus(focus)
                        .role(Role::TextInput)
                        .aria_label(placeholder)
                        .aria_value(typed_query)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(typography::BODY))
                        .text_color(colors.ink)
                        .when(models, |d| {
                            d.text_size(px(typography::PRIMARY))
                                .when(show_placeholder, |d| d.text_color(colors.muted))
                        })
                        .when(model_list, |d| {
                            d.cursor_text()
                                .flex()
                                .items_center()
                                .gap(px(1.))
                                .on_click(cx.listener(|app, _, _, _| {
                                    app.send(NativeInput::SelectModelQuery(false))
                                }))
                                .when(show_placeholder, |d| d.child(search_caret(colors.ink)))
                        })
                        .child(
                            div()
                                .truncate()
                                .when(selected, |d| {
                                    d.bg(colors.selected).text_color(colors.selected_ink)
                                })
                                .child(query),
                        )
                        .when(model_list && !show_placeholder && !selected, |d| {
                            d.child(search_caret(colors.ink))
                        }),
                )
                .child(
                    control("dismiss", "Esc")
                        .aria_label(dismiss)
                        .when(models, |d| {
                            d.text_color(colors.muted).text_size(px(typography::SMALL))
                        })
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
                .pt(if models { px(models::GAP) } else { px(8.) })
                .when(picker.is_none(), |d| d.child(filters))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .when(count > 0, |d| d.child(list))
                        .when(count == 0, |d| {
                            d.justify_center()
                                .px_2()
                                .text_size(px(typography::PRIMARY))
                                .text_color(colors.muted)
                                .child(empty_message)
                        }),
                ),
        )
        .when(picker.is_none(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pt_2()
                    .mt_2()
                    .border_t_1()
                    .border_color(colors.border)
                    .text_color(colors.muted)
                    .text_size(px(typography::SMALL))
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "result" } else { "results" }
                    ))
                    .child(div().flex_1())
                    .child("↑ ↓  Navigate")
                    .child("↵  Choose"),
            )
        })
}

fn source_icon(source: &str) -> Icon {
    match source {
        "accounts" => Icon::Account,
        "all" => Icon::Commands,
        "commands" => Icon::Terminal,
        "files" => Icon::File,
        "marketplaces" => Icon::Folder,
        "media" => Icon::Wave,
        "memories" => Icon::Bookmark,
        "models" => Icon::Model,
        "modes" | "permissions" => Icon::Shield,
        "packages" => Icon::Archive,
        "processes" => Icon::Bolt,
        "remote" => Icon::Open,
        "roadmaps" => Icon::Branch,
        "runners" => Icon::Sandbox,
        "skills" => Icon::Skill,
        "themes" => Icon::Theme,
        "threads" => Icon::Threads,
        _ => Icon::Tool,
    }
}

fn search_caret(ink: Rgba) -> Div {
    div().flex_none().w(px(1.)).h(px(16.)).bg(ink)
}
