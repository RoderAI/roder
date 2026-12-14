use super::*;
use crate::icons::{Icon, Tip, button};
use crate::theme::ChromeColors;
use crate::typography;
use roder_tui::NativeDictation;

fn microphone(state: NativeDictation, colors: ChromeColors, cx: &Context<Workspace>) -> AnyElement {
    match state {
        NativeDictation::Idle => button("mic", Icon::Mic, "Dictate", "Start dictation", colors)
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::ToggleDictation)))
            .into_any_element(),
        NativeDictation::Recording => {
            let red = rgb(0xd33d38);
            button(
                "mic",
                Icon::Stop,
                "Stop dictation",
                "Stop and transcribe · Esc to cancel",
                ChromeColors {
                    ink: rgb(0xffffff),
                    ..colors
                },
            )
            .bg(red)
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::ToggleDictation)))
            .into_any_element()
        }
        NativeDictation::Transcribing => div()
            .id("mic")
            .role(Role::Label)
            .aria_label("Transcribing")
            .tooltip(move |_, cx| cx.new(|_| Tip("Transcribing…".into(), colors)).into())
            .flex_none()
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::Wave.draw(colors.muted))
            .into_any_element(),
    }
}

pub(super) fn actions(
    s: &NativeViewState,
    editor: &Workspace,
    colors: ChromeColors,
    viewport: &Viewport<'_>,
    cx: &Context<Workspace>,
) -> Div {
    // Running turns add two controls. Preserve the hit targets and shed
    // labels first as a split gets narrower.
    let label_space = viewport.width
        - px(if s.active_turn.is_some() { 34. } else { 0. })
        - px(if s.working { 34. } else { 0. });
    let policy_label = label_space >= px(490.);
    let model_label = label_space >= px(350.);
    let permissions = if policy_label {
        "Change permissions".to_owned()
    } else {
        format!("Change permissions · {}", s.mode)
    };
    let ink = colors.selected_ink;
    let on_surface = ChromeColors { ink, ..colors };
    let primary = ChromeColors {
        ink: colors.selected,
        ..colors
    };
    let mut row = div()
        .flex_none()
        .h(px(30.))
        .flex()
        .items_center()
        .when(model_label, |d| d.gap_1())
        .child(
            button("attach", Icon::Plus, "Add files", "Add files", on_surface)
                .on_click(cx.listener(|app, _, _, cx| app.attach_files(cx))),
        );
    if let Some(id) = s.queue_edit {
        return row
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(typography::UI))
                    .text_color(colors.muted)
                    .child(if s.queue_edit_uncertain {
                        "Check queue · Pause unconfirmed"
                    } else {
                        "Editing · Queue paused"
                    }),
            )
            .child(control("cancel-queue-edit", "Cancel").on_click(cx.listener(
                move |app, _, _, _| {
                    app.send(NativeInput::FinishQueueEdit { id, save: false });
                },
            )))
            .child(
                crate::workspace::control_base("save-queue-edit", "Save")
                    .rounded_full()
                    .px_3()
                    .bg(ink)
                    .text_color(colors.selected)
                    .hover(|d| d.bg(ink.opacity(0.88)))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::FinishQueueEdit { id, save: true });
                    })),
            );
    }
    row = row
        .child(
            div()
                .id("policy")
                .relative()
                .role(Role::Button)
                .aria_label(s.mode.clone())
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .h_full()
                .px_1()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(typography::UI))
                .text_color(ink)
                .tooltip(move |_, cx| cx.new(|_| Tip(permissions.clone(), colors)).into())
                .hover(|d| d.bg(ink.opacity(0.09)))
                .child(Icon::Shield.draw(ink.opacity(0.75)))
                .when(policy_label, |d| {
                    d.child(div().min_w_0().truncate().child(s.mode.clone()))
                        .child(Icon::Chevron.draw(ink.opacity(0.7)))
                })
                .when(!policy_label, |d| d.w(px(30.)).flex_none().justify_center())
                .when(viewport.active, |d| d.child(editor.policy_anchor(s)))
                .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Permissions))),
        )
        .child(div().flex_1());
    if s.model_switch_pending || s.signing_in {
        row = row.child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(typography::UI))
                .text_color(colors.muted)
                .child(if s.signing_in {
                    "Finish sign-in in your browser…"
                } else {
                    "Switching model…"
                }),
        );
    } else {
        row = row.child(editor.model_trigger(s, viewport, model_label, cx));
    }
    row = row.child(microphone(s.dictation, on_surface, cx));
    if let Some(turn) = s.active_turn.clone() {
        row = row.child(
            button(
                "steer",
                Icon::Steer,
                "Steer now",
                crate::input::shortcut("Steer the running turn (⌘Enter)", "Steer the running turn"),
                on_surface,
            )
            .on_click(
                cx.listener(move |app, _, _, _| app.send(NativeInput::SteerComposer(turn.clone()))),
            ),
        );
    }
    if s.working {
        row = row.child(
            button(
                "queue",
                Icon::Queue,
                "Queue",
                "Queue follow-up · Return",
                on_surface,
            )
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::QueueComposer))),
        );
    }
    let action = if s.active_turn.is_some() {
        button(
            "interrupt",
            Icon::Stop,
            "Interrupt",
            "Stop turn · Esc",
            primary,
        )
        .on_click(cx.listener(|app, _, _, _| {
            app.send(NativeInput::CancelDictation);
            app.event(key(KeyCode::Esc, KeyModifiers::NONE));
        }))
    } else if s.working {
        return row;
    } else {
        button("send", Icon::Send, "Send", "Send · Return", primary).on_click(
            cx.listener(|app, _, _, _| app.event(key(KeyCode::Enter, KeyModifiers::NONE))),
        )
    };
    row.child(action.size(px(28.)).bg(ink))
}
