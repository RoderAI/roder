//! Follow-ups stay attached to their thread while the daemon owns dispatch order.
mod lift;
mod menu;

use super::{NativeInput, NativeViewState, Workspace};
use crate::icons::{Icon, Tip};
use crate::theme::ChromeColors;
use crate::typography;
use gpui::{prelude::*, *};
use roder_tui::NativeQueueAction as Action;
use std::sync::Arc;

pub(super) const ROW: f32 = 35.;
const THUMB: f32 = 24.;

#[derive(Default)]
struct QueueState {
    scroll: UniformListScrollHandle,
    menu: Option<menu::Open>,
}

#[derive(Clone, Copy)]
struct Moving {
    scope: EntityId,
    id: u64,
}

pub(super) fn stack(
    frame: Arc<NativeViewState>,
    composer: Div,
    colors: ChromeColors,
    pane: &super::Viewport<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let count = frame.queued.len();
    let height = pane.queue_height(count);
    // Observe empty frames too, without keeping the drag scope alive.
    let motion = window.use_keyed_state(("queue-lift", pane.tab), cx, |_, _| {
        std::cell::RefCell::new(lift::Motion::default())
    });
    if count == 0 {
        motion.read(cx).borrow_mut().clear(&frame.thread_id);
        return composer;
    }
    let narrow = pane.width < px(430.);
    // A different thread, or a queue emptied during a drag, gets a new scope.
    let key = SharedString::from(format!("follow-ups-{}", frame.thread_id));
    let state = window.use_keyed_state(key, cx, |_, _| QueueState::default());
    let scroll = state.read(cx).scroll.clone();
    if !pane.active && state.read(cx).menu.is_some() {
        state.update(cx, |state, _| state.menu = None);
    }
    let menu = menu::current(&state, &frame, cx);
    let rows = state.clone();
    let viewport = scroll.0.borrow().base_handle.clone();
    let animate =
        pane.active && !cx.reduce_motion() && frame.queue_edit.is_none() && menu.is_none();
    let lift = motion.read(cx).borrow_mut().update(
        &frame.thread_id,
        &frame.queued,
        height,
        &viewport,
        animate,
        std::time::Instant::now(),
    );
    if lift.progress < 1. {
        window.request_animation_frame();
    }
    let list = uniform_list(
        "follow-ups",
        count,
        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            range
                .map(|i| {
                    row(&frame, i, &rows, colors, &viewport, narrow, cx)
                        .when(i >= lift.first && lift.progress < 1., |d| {
                            d.opacity(0.25 + 0.75 * lift.progress)
                        })
                })
                .collect()
        }),
    )
    .track_scroll(&scroll)
    .flex_none()
    .h(height)
    .w_full();

    // Extend the tray under the rounded composer without leaving a gutter
    // or taking any space from the transcript beyond the visible rows.
    let tray = div()
        .id("queued-followups")
        .role(Role::Group)
        .aria_label("Queued messages")
        .relative()
        .mx(px(14.))
        .when(narrow, |d| d.mx(px(6.)))
        .flex_none()
        .overflow_hidden()
        .rounded_t(px(16.))
        .border_1()
        .border_color(colors.border.opacity(0.72))
        .bg(colors.panel)
        .pt(px(1.))
        .pb(px(10.))
        .mb(-px(13.))
        .child(
            div()
                .relative()
                .h(lift.height)
                .overflow_hidden()
                .child(list)
                .child(super::scrollbar(scroll, height, colors.muted)),
        );
    let stack = div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .child(tray)
        .child(composer);
    match menu {
        Some(open) => menu::overlay(stack, open, state, colors, cx),
        None => stack,
    }
}

fn row(
    frame: &Arc<NativeViewState>,
    index: usize,
    state: &Entity<QueueState>,
    colors: ChromeColors,
    viewport: &ScrollHandle,
    narrow: bool,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let id = frame.queued[index].0;
    let item = Moving {
        scope: state.entity_id(),
        id,
    };
    let text = &frame.queued[index].1;
    if let Some(editing) = frame.queue_edit {
        return div()
            .id(("queued-row", id))
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .px_3()
            .gap_2()
            .text_size(px(typography::UI))
            .text_color(colors.muted)
            .when(editing == id, |d| {
                d.text_color(colors.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Icon::Pencil.draw(colors.ink).size(px(14.)))
            })
            .child(div().min_w_0().truncate().child(compact(text, false)));
    }
    let paused = text.strip_prefix("Paused · Edit and save to retry · ");
    let multiple = frame.queued.len() > 1;
    let hint = if multiple {
        "Click to edit · Drag to reorder"
    } else {
        "Click to edit"
    };
    let path = frame.queued_previews.get(&id);
    let display = compact(paused.unwrap_or(text), path.is_some());
    let tip = if display.len() > 48 || path.is_some() {
        format!("{}\n\n{hint}", compact(text, false))
    } else {
        hint.into()
    };
    let preview = div()
        .id(("queued-prompt", id))
        .role(Role::Label)
        .aria_label(format!("Queued · {text}"))
        .aria_description(hint)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .text_size(px(typography::PRIMARY))
        .line_height(px(typography::PRIMARY_LINE))
        .text_color(colors.ink)
        .cursor_pointer()
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), colors)).into())
        .on_click(cx.listener(move |app, _, _, _| app.send(NativeInput::Queue(id, Action::Edit))))
        .child(leading(multiple, colors))
        .when_some(path, |d, path| d.child(thumbnail(path, colors)))
        .when(multiple, |d| {
            let viewport = viewport.clone();
            let path = path.cloned();
            let text = display.clone();
            d.cursor_grab().on_drag(item, move |_, _, _, cx| {
                cx.new(|_| Preview {
                    text: text.clone(),
                    path: path.clone(),
                    colors,
                    viewport: viewport.clone(),
                })
            })
        })
        .child(div().min_w_0().truncate().child(display));

    let steer = frame.active_turn.is_some();
    let target = frame.clone();
    div()
        .id(("queued-row", id))
        .flex()
        .items_center()
        .w_full()
        .h(px(ROW))
        .group("queue-row")
        .pr(px(8.))
        .drag_over::<Moving>(move |d, moving, _, _| {
            if moving.scope != item.scope {
                return d;
            }
            let line = colors.ink.opacity(0.72);
            match place(&target.queued, moving.id, id) {
                Some(true) => d.border_b_2().border_color(line),
                Some(false) => d.border_t_2().border_color(line),
                None => d,
            }
        })
        .on_drop(cx.listener(move |app, moving: &Moving, _, _| {
            if moving.scope == item.scope
                && let Some(frame) = app.editor()
                && let Some(after) = place(&frame.queued, moving.id, id)
            {
                app.send(NativeInput::Queue(
                    moving.id,
                    Action::Move {
                        target_id: id,
                        after,
                    },
                ));
            }
        }))
        .child(preview)
        .when(paused.is_some(), |d| {
            d.child(
                crate::workspace::control(("review-queued", id), "Review & retry")
                    .bg(colors.selected)
                    .text_color(colors.selected_ink)
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::Queue(id, Action::Edit))
                    })),
            )
        })
        .when(steer, |d| {
            d.child(
                action(("steer-queued", id), "Steer", Icon::TurnRight, colors)
                    .aria_description("Send this message into the current turn")
                    .when(narrow, |d| {
                        d.w(px(28.))
                            .tooltip(move |_, cx| cx.new(|_| Tip("Steer".into(), colors)).into())
                    })
                    .when(!narrow, |d| {
                        d.gap(px(6.))
                            .px(px(11.))
                            .text_size(px(typography::UI))
                            .child("Steer")
                    })
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::Queue(id, Action::Steer))
                    })),
            )
        })
        .child(
            action(("delete-queued", id), "Delete", Icon::Trash, colors)
                .w(px(28.))
                .tooltip(move |_, cx| {
                    cx.new(|_| Tip("Delete queued message".into(), colors))
                        .into()
                })
                .on_click(cx.listener(move |app, _, _, _| {
                    app.send(NativeInput::Queue(id, Action::Remove))
                })),
        )
        .child(menu::trigger(id, state, colors, cx))
}

fn leading(multiple: bool, colors: ChromeColors) -> Div {
    let tint = colors.muted.opacity(0.78);
    div()
        .relative()
        .flex_none()
        .w(px(32.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::Queued.draw(tint).size(px(13.)))
        .when(multiple, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(2.5))
                    .invisible()
                    .group_hover("queue-row", |d| d.visible())
                    .child(Icon::Grip.draw(tint).size(px(10.))),
            )
        })
}

fn thumbnail(path: &std::path::Path, colors: ChromeColors) -> Div {
    div()
        .size(px(THUMB))
        .mr(px(6.))
        .flex_none()
        .rounded(px(4.))
        .overflow_hidden()
        .border_1()
        .border_color(colors.border)
        .child(
            img(crate::thumbnails::source(path.to_owned()))
                .size_full()
                .object_fit(ObjectFit::Cover),
        )
}

fn action(
    id: (&'static str, u64),
    label: &'static str,
    icon: Icon,
    colors: ChromeColors,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_color(colors.muted)
        .cursor_pointer()
        .hover(|d| d.bg(colors.ink.opacity(0.065)).text_color(colors.ink))
        .active(|d| d.bg(colors.ink.opacity(0.12)))
        .child(icon.draw(colors.muted))
}

// Drop onto the target's slot. Resolve both IDs again on release since a
// different client or a completed turn can change the list mid-drag.
fn place(rows: &[(u64, String)], moving: u64, target: u64) -> Option<bool> {
    let from = rows.iter().position(|(id, _)| *id == moving)?;
    let to = rows.iter().position(|(id, _)| *id == target)?;
    (from != to).then_some(from < to)
}

fn compact(text: &str, thumbnail: bool) -> String {
    // Keep the filename for an image-only prompt, or if the preview is unavailable.
    let text = match text.rsplit_once('\n') {
        Some((message, suffix)) if thumbnail && suffix.starts_with("attached image: ") => message,
        _ => text,
    };
    let end = text.floor_char_boundary(512);
    let mut line = text[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if end < text.len() {
        line.push('…');
    }
    line
}

struct Preview {
    text: String,
    path: Option<std::path::PathBuf>,
    colors: ChromeColors,
    viewport: ScrollHandle,
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.viewport.bounds();
        let cursor = window.mouse_position();
        // Continue revealing rows while the pointer rests near either edge.
        if bounds.contains(&cursor) {
            let mut offset = self.viewport.offset();
            let delta = edge_delta(cursor.y - bounds.top(), bounds.size.height);
            let y = (offset.y + delta).clamp(-self.viewport.max_offset().y, px(0.));
            if offset.y != y {
                offset.y = y;
                self.viewport.set_offset(offset);
                window.request_animation_frame();
            }
        }
        let c = self.colors;
        div()
            .mt(px(3.))
            .w((bounds.size.width - px(138.)).max(px(100.)))
            .h(px(ROW - 6.))
            .rounded(px(10.))
            .shadow_md()
            .border_1()
            .border_color(c.border)
            .bg(c.selected)
            .text_color(c.selected_ink)
            .text_size(px(typography::PRIMARY))
            .px_2()
            .flex()
            .items_center()
            .child(Icon::Queued.draw(c.selected_ink).size(px(13.)).mr(px(8.)))
            .when_some(self.path.as_ref(), |d, path| d.child(thumbnail(path, c)))
            .child(div().min_w_0().truncate().child(self.text.clone()))
    }
}

fn edge_delta(y: Pixels, height: Pixels) -> Pixels {
    let edge = px(15.);
    ((edge - y).max(px(0.)) - (y - height + edge).max(px(0.))) * 0.26
}

#[cfg(test)]
mod tests {
    use super::{compact, edge_delta, place, px};

    #[test]
    fn drop_resolves_live_positions_instead_of_ordering_ids_or_matching_text() {
        let rows = [
            (80, "same".into()),
            (52, "same".into()),
            (77, "same".into()),
        ];
        assert_eq!(place(&rows, 80, 52), Some(true));
        assert_eq!(place(&rows, 77, 80), Some(false));
        assert_eq!(place(&rows, 52, 52), None);
        assert_eq!(place(&rows[1..], 80, 77), None);
        assert_eq!(place(&rows[1..], 77, 80), None);
    }

    #[test]
    fn only_dragging_at_an_edge_scrolls_the_queue() {
        assert!(edge_delta(px(3.), px(120.)) > px(0.));
        assert_eq!(edge_delta(px(20.), px(120.)), px(0.));
        assert_eq!(edge_delta(px(100.), px(120.)), px(0.));
        assert!(edge_delta(px(117.), px(120.)) < px(0.));
    }

    #[test]
    fn preview_flattens_multiline_prompts() {
        assert_eq!(compact("  follow\nup\t📌 \n", false), "follow up 📌");
        assert!(compact(&"📌".repeat(512), true).ends_with('…'));
    }

    #[test]
    fn thumbnail_replaces_only_the_redundant_image_label() {
        let text = "Compare these colours\nattached image: design.png";
        assert_eq!(compact(text, true), "Compare these colours");
        assert!(compact(text, false).ends_with("design.png"));
        assert_eq!(
            compact("attached image: design.png", true),
            "attached image: design.png"
        );
        assert!(compact("Look\nattached files: a.png, b.rs", true).ends_with("b.rs"));
    }
}
