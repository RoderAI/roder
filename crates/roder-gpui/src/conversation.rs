mod history;
use crate::{
    theme,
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

pub fn conversation(
    frame: std::sync::Arc<NativeViewState>,
    scroll: &ListState,
    focus: &FocusHandle,
    project: &str,
    editor: &Workspace,
    cx: &Context<Workspace>,
) -> Div {
    let s = &*frame;
    let colors = theme::ChromeColors::new(Some(s));
    let accent = if s.custom_theme {
        rgb(theme::color(s.accent, 0xf38ace))
    } else {
        colors.ink
    };
    let bg = rgb(s
        .background
        .map_or(theme::GROUND, |c| theme::color(c, theme::GROUND)));
    let ink = colors.ink;
    let muted = colors.muted;
    let mut timeline = div()
        .id("conversation")
        .min_h_0()
        .flex_1()
        .flex()
        .flex_col()
        .p_5()
        .gap_3();
    if let Some(goal) = &s.goal {
        timeline = timeline.child(label("goal", goal.clone()).text_color(accent));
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
        timeline = timeline.child(team);
    }
    let workspace = div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if s.messages.is_empty() { 20. } else { 15. }))
                .child(project.to_owned()),
        )
        .when_some(s.branch.clone(), |d, name| {
            d.child(
                div()
                    .text_sm()
                    .truncate()
                    .text_color(muted)
                    .child(format!("·  {name}")),
            )
        });
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(workspace)
        .when(s.status != "Ready", |d| {
            d.child(
                label("status", s.status.clone())
                    .text_sm()
                    .text_color(muted),
            )
        })
        .when(
            s.messages.is_empty() && s.composer_picker().is_none(),
            |d| {
                d.child(
                    control("welcome-threads", "Resume a thread")
                        .border_1()
                        .border_color(colors.border)
                        .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
                )
            },
        );
    if s.messages.is_empty() {
        timeline = timeline.child(div().flex_1()).child(header);
    } else {
        timeline = timeline.child(header.px_3());
    }
    if s.older_history || (!s.messages.is_empty() && s.loaded_history_items > 0) {
        timeline = timeline.child(history::navigation(s, scroll, colors, cx));
    }
    if !s.messages.is_empty() {
        let frame = frame.clone();
        let composer = focus.clone();
        timeline = timeline.child(
            list(
                scroll.clone(),
                cx.processor(move |app, i: usize, window, cx| {
                    let m = &frame.messages[i];
                    let s = &*frame;
                    let row = if !m.tools.is_empty() {
                        crate::tool_rows::activity(&m.tools, i, &frame, app, window, cx)
                    } else {
                        let user = m.role == "You";
                        let compact = m.role == "Turn";
                        let heading = div()
                            .text_size(px(12.))
                            .text_color(if user { accent } else { muted })
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(m.role);
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_size(px(14.))
                            .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                            .rounded_lg()
                            .px_3()
                            .py_2()
                            .when(user, |d| {
                                d.bg(if s.custom_theme {
                                    rgb(theme::color(s.user_background, 0x28252d))
                                } else {
                                    colors.selected
                                })
                                .rounded(px(16.))
                            })
                            .when(!compact && !user && m.role != "Roder", |d| d.child(heading))
                            .child(if matches!(m.role, "Roder" | "Reasoning" | "Plan") {
                                crate::markdown::render(i, &m.text, accent, &app.selection, cx)
                                    .into_any_element()
                            } else {
                                let text = StyledText::new(m.text.clone()).with_highlights(
                                    app.selection.highlights((i, 0), &m.text, vec![], accent),
                                );
                                crate::selection::selectable(
                                    (i, 0),
                                    m.text.len(),
                                    text.layout().clone(),
                                    cx,
                                )
                                .id(("message", i))
                                .role(Role::Label)
                                .aria_label(m.text.clone())
                                .child(text)
                                .text_size(px(if compact { 12. } else { 15. }))
                                .text_color(rgb(theme::color(
                                    m.color,
                                    theme::color(s.text, 0xe2e3e7),
                                )))
                                .into_any_element()
                            })
                            .when_some(m.detail.as_ref(), |d, detail| {
                                d.child(
                                    label(("detail", i), detail.clone())
                                        .font_family("monospace")
                                        .text_size(px(13.)),
                                )
                            })
                    };
                    let bubble = row.when(!m.images.is_empty(), |row| {
                        row.when(m.images.len() > 1, |d| d.w_full())
                            .child(crate::images::gallery(
                                &m.images, i, colors, &composer, window, cx,
                            ))
                    });
                    div()
                        .w_full()
                        .flex()
                        .when(m.role == "You", |d| d.justify_end())
                        .child(bubble.max_w_full())
                        .into_any_element()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full(),
        );
        if !scroll.is_following_tail() {
            timeline = timeline
                .relative()
                .child(history::jump_to_latest(scroll, colors, cx));
        }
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
        .rounded(px(19.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.selected)
        .p_3()
        .gap_3();

    let tools = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            control("attach", "＋")
                .aria_label("Add files")
                .text_size(px(19.))
                .on_click(cx.listener(|app, _, _, cx| app.attach_files(cx))),
        )
        .child(
            control("policy", format!("{}  ⌄", s.mode))
                .aria_label(s.mode.clone())
                .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Permissions))),
        )
        .child(div().flex_1())
        .when(s.model_switch_pending, |d| {
            d.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(13.))
                    .text_color(colors.muted)
                    .child("Switching model..."),
            )
        })
        .when(!s.model_switch_pending, |d| {
            d.child(editor.model_trigger(s, cx))
        })
        .when_some(s.active_turn.clone(), |d, turn| {
            d.child(control("steer", "Steer now").on_click(
                cx.listener(move |app, _, _, _| app.send(NativeInput::SteerComposer(turn.clone()))),
            ))
            .child(control("interrupt", "Interrupt").on_click(
                cx.listener(|app, _, _, _| app.event(key(KeyCode::Esc, KeyModifiers::NONE))),
            ))
        })
        .child(
            control("send", if s.working { "Queue" } else { "↑" })
                .aria_label(if s.working { "Queue" } else { "Send" })
                .rounded_full()
                .bg(accent)
                .text_color(bg)
                .on_click(cx.listener({
                    let working = s.working;
                    move |app, _, _, _| {
                        if working {
                            app.send(NativeInput::QueueComposer)
                        } else {
                            app.event(key(KeyCode::Enter, KeyModifiers::NONE))
                        }
                    }
                })),
        );
    let mut footer = div().flex().flex_col().flex_none().px_5().pb_3().gap_2();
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
    for (i, (name, path, image)) in s.attachments.iter().enumerate() {
        let label = name.clone();
        strip = strip.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .when_some(path.clone().filter(|_| *image), |d, p| {
                    d.child(crate::images::thumbnail(("attachment", i), p, 42.).w(px(42.)))
                })
                .child(name.clone())
                .child(control(("remove-image", i), "Remove").on_click(cx.listener(
                    move |app, _, _, _| app.send(NativeInput::RemoveAttachment(i, label.clone())),
                ))),
        );
    }
    if !s.attachments.is_empty() {
        input = input.child(strip);
    }
    input = input.child(crate::composer::field(s, ink, muted, accent, editor, cx));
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
    for (i, (id, name)) in s.mentions.iter().enumerate().take(8) {
        let id = id.clone();
        footer =
            footer.child(control(("mention", i), name.clone()).on_click(
                cx.listener(move |app, _, _, _| app.send(NativeInput::Mention(id.clone()))),
            ));
    }
    if let Some(voice) = &s.voice {
        footer = footer.child(voice.clone());
    }
    let mut queue = div()
        .id("queued-followups")
        .max_h(px(116.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();
    for (i, (id, queued)) in s.queued.iter().enumerate() {
        let mut row = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .truncate()
                .child(label(("queued-prompt", i), format!("Queued · {queued}"))),
        );
        for (label, action) in [
            ("Edit", roder_tui::NativeQueueAction::Edit),
            ("Steer", roder_tui::NativeQueueAction::Steer),
            ("Remove", roder_tui::NativeQueueAction::Remove),
        ] {
            let id = *id;
            row = row.child(control((label, i), label).on_click(
                cx.listener(move |app, _, _, _| app.send(NativeInput::Queue(id, action))),
            ));
        }
        queue = queue.child(row);
    }
    if !s.queued.is_empty() {
        footer = footer.child(queue);
    }
    for event in s.events.iter().rev().take(5) {
        footer = footer.child(event.clone());
    }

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
        .child(
            div()
                .w_full()
                .max_w(px(846.))
                .mx_auto()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(timeline),
        )
        .child(
            footer
                .max_w(px(846.))
                .mx_auto()
                .w_full()
                .child(input.child(tools)),
        )
}
