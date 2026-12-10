use crate::{
    theme,
    workspace::{Workspace, control},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeViewState};

fn key(code: KeyCode, mods: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, mods))
}
fn label(id: impl Into<ElementId>, text: String) -> Stateful<Div> {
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
    let accent = rgb(theme::color(s.accent, 0xf38ace));
    let bg = rgb(s
        .background
        .map_or(theme::GROUND, |c| theme::color(c, theme::GROUND)));
    let ink = rgb(theme::color(s.text, 0xe2e3e7));
    let muted = rgb(theme::color(s.muted, 0xa4a5ac));
    let mut timeline = div()
        .id("conversation")
        .min_h_0()
        .flex_1()
        .flex()
        .flex_col()
        .p_5()
        .gap_3();
    if s.older_history {
        timeline = timeline.child(
            control("history", "Load earlier messages")
                .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::MoreHistory))),
        );
    }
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
    if s.messages.is_empty() {
        timeline = timeline.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .justify_center()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_color(accent)
                        .font_family("monospace")
                        .text_size(px(32.))
                        .child("❯_"),
                )
                .child(
                    div()
                        .text_size(px(23.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Work in {project}")),
                )
                .child(
                    control("welcome-threads", "Resume a thread")
                        .border_1()
                        .border_color(muted.opacity(0.35))
                        .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Threads))),
                ),
        );
    }
    if !s.messages.is_empty() {
        let frame = frame.clone();
        timeline = timeline.child(
            list(
                scroll.clone(),
                cx.processor(move |app, i: usize, _, cx| {
                    let m = &frame.messages[i];
                    let s = &*frame;
                    let row = if !m.tools.is_empty() {
                        crate::tool_rows::activity(&m.tools, i, &frame, app, cx)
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
                            .font_family("monospace")
                            .text_size(px(14.))
                            .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                            .rounded_lg()
                            .px_3()
                            .py_2()
                            .when(user, |d| {
                                d.bg(rgb(theme::color(s.user_background, 0x28252d)))
                            })
                            .when(!compact, |d| d.child(heading))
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
                    row.when(!m.images.is_empty(), |row| {
                        row.child(div().w_full().flex().flex_wrap().gap_2().children(
                            m.images.iter().enumerate().map(|(j, path)| {
                                let gallery = m.images.len() > 1;
                                crate::images::thumbnail(
                                    SharedString::from(format!("inline-{i}-{j}")),
                                    path.clone(),
                                    if gallery { 100. } else { 180. },
                                )
                                .when(gallery, |d| d.w(px(140.)))
                            }),
                        ))
                    })
                    .into_any_element()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full(),
        );
    }
    let mut input = div()
        .id("composer")
        .on_drop(cx.listener(|app, path: &std::path::PathBuf, _, _| {
            app.send(NativeInput::AttachImages(vec![path.clone()]));
        }))
        .track_focus(focus)
        .role(Role::TextInput)
        .aria_label("Message")
        .aria_value(s.composer.clone())
        .cursor_text()
        .flex()
        .flex_col()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0x46404c))
        .bg(bg)
        .p_3()
        .gap_3();
    input = input.child(crate::composer::field(s, ink, muted, accent, editor, cx));
    let tools = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            control("attach", "Attach image")
                .on_click(cx.listener(|app, _, _, cx| app.attach_images(cx))),
        )
        .child(control("model", s.model.clone()).on_click(
            cx.listener(|app, _, _, _| app.event(key(KeyCode::Char('p'), KeyModifiers::CONTROL))),
        ))
        .child(control("policy", s.mode.clone()).on_click(
            cx.listener(|app, _, _, _| app.event(key(KeyCode::BackTab, KeyModifiers::SHIFT))),
        ))
        .child(div().flex_1())
        .when(s.working, |d| {
            d.child(control("steer", "Steer now").on_click(
                cx.listener(|app, _, _, _| app.event(key(KeyCode::Enter, KeyModifiers::NONE))),
            ))
            .child(control("interrupt", "Interrupt").on_click(
                cx.listener(|app, _, _, _| app.event(key(KeyCode::Esc, KeyModifiers::NONE))),
            ))
        })
        .child(
            control("send", if s.working { "Queue" } else { "Send  ↑" })
                .bg(accent)
                .text_color(rgb(0x1a1820))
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
    for (i, (name, path)) in s.attachments.iter().enumerate() {
        let label = name.clone();
        strip = strip.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .when_some(path.clone(), |d, p| {
                    d.child(crate::images::thumbnail(("attachment", i), p, 42.).w(px(42.)))
                })
                .child(name.clone())
                .child(control(("remove-image", i), "Remove").on_click(cx.listener(
                    move |app, _, _, _| app.send(NativeInput::RemoveImage(i, label.clone())),
                ))),
        );
    }
    if !s.attachments.is_empty() {
        footer = footer.child(strip);
    }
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
        footer = footer.child(row);
    }
    for event in s.events.iter().rev().take(5) {
        footer = footer.child(event.clone());
    }

    div()
        .on_drop(cx.listener(|app, paths: &ExternalPaths, _, _| {
            app.send(NativeInput::AttachImages(paths.paths().to_vec()));
        }))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .bg(bg)
        .text_color(ink)
        .child(
            div()
                .px_5()
                .pt_4()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if s.messages.is_empty() {
                            "".into()
                        } else {
                            s.title.clone()
                        }),
                )
                .child(
                    label("status", s.status.clone())
                        .text_size(px(12.))
                        .text_color(muted),
                ),
        )
        .child(timeline)
        .child(footer.child(input.child(tools)).child(
            div().text_size(px(11.)).text_color(muted).child(format!(
                "{}  ·  {} tokens  ·  {}",
                s.reasoning,
                s.tokens,
                s.thread_id.get(..8).unwrap_or(&s.thread_id)
            )),
        ))
}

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

pub fn update_list(list: &ListState, previous: Option<&NativeViewState>, next: &NativeViewState) {
    let new = &next.messages;
    let Some(previous) = previous.filter(|p| p.thread_id == next.thread_id) else {
        list.reset(new.len());
        list.set_follow_mode(FollowMode::Tail);
        return;
    };
    let old = &previous.messages;
    if previous.older_history
        && next.loaded_history_items > previous.loaded_history_items
        && !old.is_empty()
    {
        if new.ends_with(old) {
            list.splice(0..0, new.len() - old.len());
        } else {
            // New calls can join the first existing disclosure across a page boundary.
            list.reset(new.len());
        }
        list.pause_following_tail();
        list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        return;
    }
    let shared = old.len().min(new.len());
    if let Some(first) = (0..shared).find(|&i| old[i] != new[i]) {
        list.remeasure_items(first..shared);
    }
    if old.len() != new.len() {
        list.splice(shared..old.len(), new.len() - shared);
    }
}
