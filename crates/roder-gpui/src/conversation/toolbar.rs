use super::*;
use crate::icons::{Icon, button};
use crate::theme::ChromeColors;
use crate::typography;
use roder_tui::NativeDictation;

fn dictation(s: &NativeViewState, colors: ChromeColors, cx: &Context<Workspace>) -> Div {
    let ink = colors.ink;
    let row = div()
        .flex_none()
        .h(px(30.))
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(typography::UI))
        .text_color(ink);
    let cancel = button(
        "cancel-dictation",
        Icon::Close,
        "Cancel dictation",
        "Cancel dictation · Esc",
        colors,
    )
    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::CancelDictation)));
    let Some((seconds, levels)) = s.recording_info else {
        return row
            .child(Icon::Wave.draw(colors.muted))
            .child(div().flex_1().truncate().child("Transcribing…"))
            .child(cancel);
    };
    let mut wave = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(2.))
        .overflow_hidden();
    if let Some(levels) = levels {
        if levels[63] == 0 {
            return row
                .child(wave.child("Waiting for microphone…"))
                .child(cancel);
        }
        for level in levels {
            wave = wave.child(
                div()
                    .flex_1()
                    .max_w(px(4.))
                    .rounded_full()
                    .h(px(2. + f32::from(level) * 0.36))
                    .bg(if level <= 1 { colors.muted } else { ink }),
            );
        }
    } else {
        wave = wave.child(Icon::Wave.draw(ink)).child("Recording");
    }
    row.child(wave)
        .child(format!("{}:{:02}", seconds / 60, seconds % 60))
        .child(cancel)
        .child(
            button(
                "confirm-dictation",
                Icon::Check,
                "Transcribe",
                "Transcribe into draft · Return",
                ChromeColors {
                    ink: colors.selected,
                    ..colors
                },
            )
            .size(px(28.))
            .bg(ink)
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::ToggleDictation))),
        )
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
    let model_label = label_space >= px(350.);
    let ink = colors.selected_ink;
    let on_surface = ChromeColors { ink, ..colors };
    if s.dictation != NativeDictation::Idle {
        return dictation(s, on_surface, cx);
    }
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
    if !s.messages.is_empty() && label_space >= px(384.) {
        let tab = viewport.tab;
        row = row.child(
            button(
                "thread-details",
                Icon::ModifiedFile,
                "Thread details",
                "Thread details",
                on_surface,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.details_tab = (app.details_tab != Some(tab)).then_some(tab);
                cx.notify();
            })),
        );
    }
    row = row.child(div().flex_1());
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
    row = row.child(
        button("mic", Icon::Mic, "Dictate", "Start dictation", on_surface)
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::ToggleDictation))),
    );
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
