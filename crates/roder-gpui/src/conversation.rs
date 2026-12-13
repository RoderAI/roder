mod activity;
mod history;
mod mentions;
mod queue;
mod toolbar;

const CONTENT_WIDTH: f32 = 736.;
const GUTTER: f32 = 30.;
const TOP_INSET: f32 = 8.;
use crate::{
    theme, typography,
    workspace::{Workspace, control},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gpui::{prelude::*, *};
pub use history::update_list;
use roder_tui::{NativeInput, NativeViewState};

pub(crate) fn key(code: KeyCode, mods: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, mods))
}
pub(crate) fn label(id: impl Into<ElementId>, text: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(text.clone())
        .child(text)
}

pub(crate) struct Viewport<'a> {
    pub scroll: &'a ListState,
    pub history: &'a crate::workspace::History,
    pub width: Pixels,
}

pub(crate) fn conversation(
    frame: std::sync::Arc<NativeViewState>,
    viewport: Viewport<'_>,
    focus: &FocusHandle,
    editor: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let Viewport {
        scroll,
        history,
        width,
    } = viewport;
    let s = &*frame;
    let colors = theme::ChromeColors::new(Some(s));
    let accent = if s.custom_theme() {
        rgb(theme::color(s.accent, 0xf38ace))
    } else {
        colors.ink
    };
    let bg = rgb(s
        .background
        .map_or(theme::GROUND, |c| theme::color(c, theme::GROUND)));
    let ink = colors.ink;
    let muted = colors.muted;
    let show_status = s.status_running || s.status != "Ready";
    let show_navigation = s.older_history || history.turns.len() > 2 || s.history_error.is_some();
    let centered = || {
        div()
            .w_full()
            .max_w(px(CONTENT_WIDTH + 2. * GUTTER))
            .mx_auto()
            .px(px(GUTTER))
    };
    // Keep the viewport flush with the tabs. Without a fixed header, the
    // inset belongs to the first message so it scrolls away with that row.
    let inset_timeline = s.messages.is_empty() || s.goal.is_some() || !s.team.is_empty();
    let mut timeline = div()
        .id("conversation")
        .min_h_0()
        .flex_1()
        .flex()
        .flex_col()
        .w_full()
        .when(inset_timeline, |d| d.pt(px(TOP_INSET)))
        .pb(px(if show_navigation || show_status {
            8.
        } else {
            12.
        }))
        .gap_2();
    if let Some(goal) = &s.goal {
        timeline = timeline.child(centered().child(label("goal", goal.clone()).text_color(accent)));
    }
    if !s.team.is_empty() {
        let mut team = div().flex().flex_wrap().gap_2();
        for (i, (id, title, selected)) in s.team.iter().enumerate() {
            let id = id.clone();
            team = team.child(
                control(("member", i), title.clone())
                    .when(*selected, |d| d.text_color(accent))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::TeamMember(id.clone()))
                    })),
            );
        }
        timeline = timeline.child(centered().child(team));
    }
    if s.messages.is_empty() && !s.working && s.composer_picker().is_none() {
        timeline = timeline.child(div().flex_1()).child(
            centered().flex().justify_end().child(
                control("welcome-threads", "Resume a thread")
                    .border_1()
                    .border_color(colors.border)
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
            ),
        );
    }
    if !s.messages.is_empty() {
        let rows = frame.clone();
        let composer = focus.clone();
        let media_width = (width - px(2. * GUTTER)).min(px(CONTENT_WIDTH)) - px(24.);
        let list = list(
            scroll.clone(),
            cx.processor(move |app, i: usize, window, cx| {
                let frame = &rows;
                let m = &frame.messages[i];
                let s = frame.as_ref();
                let row = if !m.tools.is_empty() {
                    crate::tool_rows::activity(i, frame, app, window, cx)
                } else {
                    let user = m.role == "You";
                    let compact = m.role == "Turn";
                    let heading = div()
                        .text_size(px(typography::SMALL))
                        .line_height(px(16.))
                        .text_color(if user { accent } else { muted })
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(m.role);
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .text_size(px(typography::BODY))
                        .line_height(px(typography::BODY_LINE))
                        .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                        .rounded_lg()
                        .min_w_0()
                        .when(!user, |d| d.w_full())
                        .px_3()
                        .py(px(if user {
                            5.
                        } else if compact {
                            1.
                        } else {
                            3.
                        }))
                        .when(user, |d| {
                            d.bg(if s.custom_theme() {
                                rgb(theme::color(s.user_background, 0x28252d))
                            } else {
                                colors.selected
                            })
                            .rounded(px(14.))
                        })
                        .when(!compact && !user && m.role != "Roder", |d| d.child(heading))
                        .child(if matches!(m.role, "Roder" | "Plan") {
                            crate::markdown::render(i, m, accent, colors, app, window, cx)
                                .into_any_element()
                        } else {
                            let text = StyledText::new(m.text.clone()).with_highlights(
                                app.selection.highlights((i, 0), &m.text, vec![], accent),
                            );
                            crate::selection::selectable(
                                div(),
                                (i, 0),
                                m.text.len(),
                                text.layout().clone(),
                                cx,
                            )
                            .id(("message", i))
                            .role(Role::Label)
                            .aria_label(m.text.clone())
                            .child(text)
                            .when(compact, |d| {
                                d.text_size(px(typography::SMALL)).line_height(px(16.))
                            })
                            .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                            .into_any_element()
                        })
                        .when_some(m.detail.as_ref(), |d, detail| {
                            d.child(
                                label(("detail", i), detail.clone())
                                    .font_family(crate::markdown::MONO)
                                    .text_size(px(typography::CODE))
                                    .line_height(px(typography::CODE_LINE)),
                            )
                        })
                };
                let bubble = row.when(!m.images.is_empty(), |row| {
                    row.child(crate::images::gallery(
                        &m.images,
                        i,
                        media_width,
                        colors,
                        &composer,
                        window,
                        cx,
                    ))
                });
                div()
                    .w_full()
                    .when(i == 0 && !s.older_history && !inset_timeline, |d| {
                        d.pt(px(TOP_INSET))
                    })
                    .px(px(GUTTER))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CONTENT_WIDTH))
                            .mx_auto()
                            .flex()
                            .when(m.role == "You", |d| d.justify_end())
                            .child(bubble.max_w_full()),
                    )
                    .into_any_element()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        timeline = timeline.child(history::viewport(
            list,
            frame.clone(),
            history,
            scroll,
            colors,
            window,
            cx,
        ));
    }
    let mut input = div()
        .id("composer")
        .on_drop(cx.listener(|app, path: &std::path::PathBuf, _, _| {
            app.send(NativeInput::AttachFiles(vec![path.clone()]));
        }))
        .when(s.palette.is_none() && s.panel.is_none(), |d| {
            d.track_focus(focus)
        })
        .role(Role::TextInput)
        .aria_label("Message")
        .aria_value(s.composer.clone())
        .cursor_text()
        .flex()
        .flex_col()
        .rounded(px(22.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.selected)
        .text_color(colors.selected_ink)
        .px_2()
        .py(px(10.))
        .gap_2();

    let tools = toolbar::actions(s, editor, colors, cx);
    let mut footer = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .max_w(px(CONTENT_WIDTH))
        .mx_auto()
        .gap_2();
    for (i, name) in s
        .suggestions
        .iter()
        .enumerate()
        .skip(s.selected_suggestion.saturating_sub(4))
        .take(6)
    {
        let name = name.clone();
        footer =
            footer.child(
                control(("suggestion", i), format!("/{name}"))
                    .when(i == s.selected_suggestion, |d| d.text_color(accent))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::Suggestion(name.clone()))
                    })),
            );
    }
    let mut strip = div()
        .id("attachments")
        .max_h(px(120.))
        .overflow_y_scroll()
        .flex()
        .flex_col();
    let mut image_index = 0;
    for (i, (name, path, image)) in s.attachments.iter().enumerate() {
        let label = name.clone();
        let caption = path.as_deref().filter(|_| *image).map_or_else(
            || name.clone(),
            |path| crate::images::caption(path, image_index),
        );
        image_index += usize::from(*image);
        strip = strip.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .when_some(path.clone().filter(|_| *image), |d, p| {
                    d.child(crate::images::thumbnail(("attachment", i), p, 42.).w(px(42.)))
                })
                .child(div().flex_1().min_w_0().truncate().child(caption))
                .child(control(("remove-image", i), "Remove").on_click(cx.listener(
                    move |app, _, _, _| app.send(NativeInput::RemoveAttachment(i, label.clone())),
                ))),
        );
    }
    if !s.attachments.is_empty() {
        input = input.child(strip);
    }
    input = input.child(crate::composer::field(
        s,
        colors.selected_ink,
        colors.composer_placeholder(),
        accent,
        editor,
        window,
        cx,
    ));
    if s.plan_count > 0 {
        footer = footer.child(
            control("toggle-plan", format!("Plan · {} steps", s.plan_count)).on_click(cx.listener(
                |app, _, _, _| app.event(key(KeyCode::Char('t'), KeyModifiers::CONTROL)),
            )),
        );
        if !s.plan_steps.is_empty() {
            footer = footer.child(
                div()
                    .id("plan")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .children(s.plan_steps.iter().cloned()),
            );
        }
    }
    for widget in &s.widgets {
        footer = footer.child(widget.clone());
    }
    for event in s.events.iter().rev().take(5) {
        footer = footer.child(event.clone());
    }
    if show_status || show_navigation {
        footer = footer.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_3()
                .when(show_navigation, |d| {
                    d.child(history::navigation(s, history, scroll, colors, cx))
                })
                .when(show_status, |d| {
                    d.child(activity::line(s, colors, bg, window, cx))
                }),
        );
    }
    let composer = div()
        .relative()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(input.child(tools).when(!s.queued.is_empty(), |d| {
            d.shadow(vec![
                BoxShadow::new(px(0.), px(2.), black().opacity(0.06)).blur_radius(px(18.)),
            ])
        }))
        .when(
            !s.mentions.is_empty() && editor.composition.is_none() && editor.switcher.is_none(),
            |d| d.child(mentions::popup(frame.clone(), colors, window, cx)),
        );
    let composer = if s.queued.is_empty() {
        composer
    } else {
        queue::stack(frame.clone(), composer, colors, window, cx)
    };

    div()
        .on_drop(cx.listener(|app, paths: &ExternalPaths, _, _| {
            app.send(NativeInput::AttachFiles(paths.paths().to_vec()));
        }))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .bg(bg)
        .text_color(ink)
        .child(timeline)
        .child(
            // Keep the side margins constant when the arrow appears, even
            // with the sidebar open or a multiline draft in the composer.
            div()
                .flex()
                .flex_none()
                .items_end()
                .w_full()
                .pb_3()
                .pl(px(GUTTER + history::scrollbar::WIDTH))
                .pr(px(history::scrollbar::WIDTH))
                .child(footer.child(composer))
                .child(history::jump_gutter(scroll, colors, cx)),
        )
        .when(!s.messages.is_empty(), |d| {
            d.child(history::scrollbar::view(
                &s.thread_id,
                scroll,
                colors,
                window,
                cx,
            ))
        })
}

fn scrollbar(scroll: UniformListScrollHandle, viewport: Pixels, ink: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let handle = &scroll.0.borrow().base_handle;
            let overflow = handle.max_offset().y;
            if overflow <= px(0.) {
                return;
            }
            let progress = (-handle.offset().y / overflow).clamp(0., 1.);
            let track = bounds.size.height;
            let height = (track * (viewport / (viewport + overflow))).max(px(20.));
            let origin = bounds.origin + point(px(0.), (track - height) * progress);
            let thumb = Bounds::new(origin, size(bounds.size.width, height));
            window.paint_quad(fill(thumb, ink.opacity(0.62)).corner_radii(px(2.)));
        },
    )
    .absolute()
    .top(px(12.))
    .bottom(px(12.))
    .right(px(4.))
    .w(px(4.))
}
