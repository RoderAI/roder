use super::{
    Action, ChromeColors, Icon, NativeInput, NativeViewState, QueueState, Workspace, action,
};
use crate::typography;
use gpui::{prelude::*, *};

#[derive(Clone, Copy)]
pub(super) struct Open {
    id: u64,
    anchor: Point<Pixels>,
    selected: usize,
}

type Entry = (&'static str, Icon, Action);

pub(super) fn trigger(
    id: u64,
    state: &Entity<QueueState>,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let expanded = state.read(cx).menu.is_some_and(|m| m.id == id);
    let state = state.clone();
    action(("queued-more", id), "More actions", Icon::More, colors)
        .w(px(28.))
        .aria_expanded(expanded)
        .when(expanded, |d| d.bg(colors.ink.opacity(0.07)))
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .on_click(move |event, _, cx| {
            state.update(cx, |state, cx| {
                state.menu = Some(Open {
                    id,
                    anchor: event.position() + point(px(12.), -px(16.)),
                    selected: 0,
                });
                cx.notify();
            });
        })
}

fn entries(rows: &[(u64, String)], id: u64) -> Option<Vec<Entry>> {
    let i = rows.iter().position(|(key, _)| *key == id)?;
    let mut items = vec![("Edit", Icon::Pencil, Action::Edit)];
    if let Some(prev) = i.checked_sub(1) {
        items.push((
            "Move up",
            Icon::Send,
            Action::Move {
                target_id: rows[prev].0,
                after: false,
            },
        ));
    }
    if let Some(next) = rows.get(i + 1) {
        items.push((
            "Move down",
            Icon::Down,
            Action::Move {
                target_id: next.0,
                after: true,
            },
        ));
    }
    Some(items)
}

pub(super) fn current(
    state: &Entity<QueueState>,
    frame: &NativeViewState,
    cx: &mut App,
) -> Option<(Open, Vec<Entry>)> {
    let mut open = state.read(cx).menu?;
    // Another client or the dispatcher can remove an item while its menu is open.
    if let Some(items) = entries(&frame.queued, open.id)
        && frame.panel.is_none()
        && frame.palette.is_none()
    {
        open.selected = open.selected.min(items.len() - 1);
        return Some((open, items));
    }
    state.update(cx, |state, _| state.menu = None);
    None
}

fn dismiss(state: &Entity<QueueState>, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.menu = None;
        cx.notify();
    });
}

pub(super) fn overlay(
    stack: Div,
    (open, items): (Open, Vec<Entry>),
    state: Entity<QueueState>,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    let outside = state.clone();
    let mut popup = div()
        .id("queued-message-menu")
        .role(Role::Group)
        .aria_label("Queued message actions")
        .occlude()
        .flex()
        .flex_col()
        .w(px(158.))
        .p_1()
        .rounded(px(12.))
        .bg(colors.panel)
        .border_1()
        .border_color(colors.border)
        .shadow_lg()
        .on_mouse_down_out(move |_, _, cx| {
            dismiss(&outside, cx);
            cx.stop_propagation();
        });
    for (i, &(label, icon, command)) in items.iter().enumerate() {
        let handle = state.clone();
        popup = popup.child(
            div()
                .id(("queue-action", i))
                .role(Role::Button)
                .aria_label(label)
                .flex()
                .items_center()
                .gap_2()
                .h(px(30.))
                .px_2()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(typography::UI))
                .text_color(colors.ink)
                .when(open.selected == i, |d| {
                    d.bg(colors.ink.opacity(0.08))
                        .font_weight(FontWeight::MEDIUM)
                })
                .on_hover(move |hover, _, cx| {
                    if *hover {
                        select(&handle, i, cx);
                    }
                })
                .child(icon.draw(colors.muted).size(px(14.)))
                .child(label)
                .on_click(cx.listener({
                    let state = state.clone();
                    move |app, _, _, cx| {
                        dismiss(&state, cx);
                        app.send(NativeInput::Queue(open.id, command));
                    }
                })),
        );
    }
    let menu = anchored()
        .position(open.anchor)
        .anchor(Anchor::BottomRight)
        .snap_to_window_with_margin(px(8.))
        .child(crate::motion::fade_in(popup, "queue-menu-enter"));
    stack.child(deferred(menu)).capture_key_down(cx.listener(
        move |app, event: &KeyDownEvent, window, cx| {
            let step = match event.keystroke.key.as_str() {
                "escape" => {
                    dismiss(&state, cx);
                    0
                }
                "enter" | "space" => {
                    dismiss(&state, cx);
                    app.send(NativeInput::Queue(open.id, items[open.selected].2));
                    0
                }
                "tab" if event.keystroke.modifiers.shift => -1,
                "up" => -1,
                "down" | "tab" => 1,
                _ => {
                    dismiss(&state, cx);
                    return;
                }
            };
            if step != 0 {
                select(
                    &state,
                    (open.selected as isize + step).rem_euclid(items.len() as isize) as usize,
                    cx,
                );
            }
            window.prevent_default();
            cx.stop_propagation();
        },
    ))
}

fn select(state: &Entity<QueueState>, index: usize, cx: &mut App) {
    state.update(cx, |state, cx| {
        if let Some(menu) = &mut state.menu
            && menu.selected != index
        {
            menu.selected = index;
            cx.notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Action, entries};

    #[test]
    fn menu_moves_relative_to_available_neighbours() {
        let rows = [(17, "a".into()), (5, "b".into()), (9, "c".into())];
        let middle = entries(&rows, 5).unwrap();
        assert!(matches!(middle[0].2, Action::Edit));
        assert!(matches!(
            middle[1].2,
            Action::Move {
                target_id: 17,
                after: false
            }
        ));
        assert!(matches!(
            middle[2].2,
            Action::Move {
                target_id: 9,
                after: true
            }
        ));
        assert_eq!(entries(&rows[1..], 5).unwrap()[1].0, "Move down");
        assert_eq!(entries(&rows[..2], 5).unwrap()[1].0, "Move up");
        assert!(entries(&rows[2..], 5).is_none());
    }
}
