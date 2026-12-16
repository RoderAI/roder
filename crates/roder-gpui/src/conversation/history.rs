//! The native viewport owns its scroll anchor, independent of the terminal timeline.
use super::progress::Row;
use super::*;
use crate::theme::ChromeColors;
use crate::typography;

use crate::icons::{self, Icon, Tip};
use crate::workspace::{History, Jump};
use std::sync::Arc;

mod rail;
pub(super) mod scrollbar;

const ESTIMATED_ROW_HEIGHT: f32 = 74.;

pub(super) fn viewport(
    list: impl IntoElement,
    frame: Arc<NativeViewState>,
    viewport: &Viewport<'_>,
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let tail = viewport.history.tail_room.clone();
    let extent = viewport.history.extent.clone();
    let scroll = viewport.scroll.clone();
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                .on_scroll(move |event, _, _| {
                    let distance = -event.delta.pixel_delta(px(20.)).y;
                    extent.wheel(distance);
                    tail.wheel(&scroll, distance);
                })
                .child(list),
        )
        .child(bottom_fade(viewport.scroll.clone(), background(&frame)))
        .child(rail::view(frame, viewport, colors, window, cx))
}

fn fade_height(remaining: Pixels, viewport: Pixels) -> Pixels {
    remaining.max(px(0.)).min(px(28.)).min(viewport / 4.)
}

// Paint after list layout so the fade tracks scrolling without moving rows
// or obscuring the last line when the composer changes height.
fn bottom_fade(scroll: ListState, bg: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if scroll.is_following_tail() {
                return;
            }
            let remaining =
                scroll.max_offset_for_scrollbar().y + scroll.scroll_px_offset_for_scrollbar().y;
            let height = fade_height(remaining, bounds.size.height);
            if height <= px(0.) {
                return;
            }
            let top = bounds.bottom() - height;
            let stops = [(0., 0.), (0.25, 0.14), (0.75, 0.86), (1., 1.)];
            for &[(start, a), (end, b)] in stops.array_windows() {
                let slice = Bounds::from_corners(
                    point(bounds.left(), top + height * start),
                    point(bounds.right(), top + height * end),
                );
                window.paint_quad(fill(
                    slice,
                    crate::titlebar::vertical(bg.opacity(a), bg.opacity(b)),
                ));
            }
        },
    )
    .absolute()
    .inset_0()
}

// Normal scrolling and prefetching never reserve space above the composer.
pub(super) fn notice(
    state: &NativeViewState,
    history: &History,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Option<Div> {
    if history.seeking() {
        return Some(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(2.))
                .text_color(colors.muted)
                .text_size(px(typography::SMALL))
                .child(
                    icons::button(
                        "history-cancel",
                        Icon::Close,
                        "Cancel jump",
                        "Cancel jump  Esc",
                        colors,
                    )
                    .aria_keyshortcuts("Escape")
                    .size(px(24.))
                    .on_click(cx.listener(|app, _, _, cx| app.jump_history(Jump::Cancel, cx))),
                )
                .child(label("history-progress", "Loading earlier messages…".into()).truncate()),
        );
    }
    let error = state
        .history_error
        .as_ref()
        .filter(|_| !history.loading(state))?
        .clone();
    Some(
        div().child(
            control("history-retry", "Retry history")
                .tooltip(move |_, cx| cx.new(|_| Tip(error.clone(), colors)).into())
                .on_click(cx.listener(|app, _, _, cx| app.jump_history(Jump::Retry, cx))),
        ),
    )
}

pub(super) fn jump_gutter(
    scroll: &ListState,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    // Centre a 24 pt hit target beside the 30 pt toolbar, inside the
    // composer's 10 pt padding and 1 pt border.
    let gutter = div()
        .w(px(GUTTER))
        .flex_none()
        .flex()
        .justify_center()
        .pb(px(14.));
    if scroll.item_count() == 0
        || scroll.is_following_tail()
        || scroll.max_offset_for_scrollbar().y <= px(0.)
        || scroll.is_scrolled_to_end() == Some(true)
    {
        return gutter;
    }
    let follow = scroll.clone();
    gutter.child(
        icons::button(
            "history-latest", Icon::Down, "Jump to latest", crate::input::shortcut("Jump to latest  ⌘End", "Jump to latest  Ctrl+End"), colors,
        )
        .aria_keyshortcuts(crate::input::shortcut("Meta+End", "Control+End"))
        .size(px(24.))
        .relative()
        // List layout can resume following after the visibility check.
        .child(canvas(|_, _, _| (), move |_, _, window, _| {
            if follow.is_following_tail() {
                window.request_animation_frame();
            }
        }).absolute().inset_0())
        .on_click(cx.listener(|app, _, _, cx| app.jump_history(Jump::Latest, cx))),
    )
}

pub(crate) fn estimate_rows(list: &ListState) {
    list.clone()
        .with_uniform_item_height(px(ESTIMATED_ROW_HEIGHT));
}

pub(crate) fn update_list(
    list: &ListState,
    previous: Option<&NativeViewState>,
    next: &NativeViewState,
    old: &[Row],
    new: &[Row],
    prepended: usize,
) {
    let Some(previous) = previous else {
        list.reset_with_uniform_height(new.len(), px(ESTIMATED_ROW_HEIGHT));
        list.set_follow_mode(FollowMode::Tail);
        return;
    };
    let added = new.partition_point(|row| row.source() < prepended);
    let top = list.logical_scroll_top();
    let anchor = old.get(top.item_ix).filter(|_| !list.is_following_tail());
    update_rows(list, old, new, added, |a, b| match (*a, *b) {
        (Row::Message(i), Row::Message(j)) if i + prepended == j => {
            let (before, after) = (&previous.messages[i], &next.messages[j]);
            Arc::ptr_eq(before, after) || before == after
        }
        (Row::Progress { reply: i, .. }, Row::Progress { reply: j, .. }) => i + prepended == j,
        _ => false,
    });
    // A newly loaded prompt can fold a block that straddles the page
    // boundary. Preserve the reader's position in the surviving suffix.
    if let Some(row) = anchor {
        let source = row.source() + prepended;
        let item_ix = new.partition_point(|row| row.source() < source)
            + usize::from(matches!(row, Row::Progress { .. }));
        if item_ix != top.item_ix + added {
            let visible = new.get(item_ix).is_some_and(|r| r.source() == source);
            list.scroll_to(ListOffset {
                item_ix: if visible {
                    item_ix
                } else {
                    item_ix.saturating_sub(1)
                },
                offset_in_item: if visible { top.offset_in_item } else { px(0.) },
            });
        }
    }
}

fn update_rows<T>(
    list: &ListState,
    old: &[T],
    new: &[T],
    added: usize,
    same: impl Fn(&T, &T) -> bool,
) -> usize {
    let delta = new.len().saturating_sub(old.len());
    let added = added.min(new.len());
    if added > 0 {
        // GPUI advances the logical anchor and preserves the intra-row offset.
        list.splice(0..0, added);
    }
    let suffix = &new[added..];
    let shared = old.len().min(suffix.len());
    if let Some(first) = (0..shared).find(|&i| !same(&old[i], &suffix[i])) {
        let last = (first..shared)
            .rfind(|&i| !same(&old[i], &suffix[i]))
            .unwrap_or(first);
        list.remeasure_items(added + first..added + last + 1);
    }
    if old.len() != suffix.len() {
        list.splice(added + shared..added + old.len(), suffix.len() - shared);
    }
    // Splice inserts unknown sizes. Seed only on page/bulk inserts and
    // offscreen appends. The live tail is measured by the next layout.
    if added > 0 || delta > 1 || (delta > 0 && !list.is_following_tail()) {
        estimate_rows(list);
    }
    added
}

#[cfg(test)]
mod tests {
    #[test]
    fn transcript_fade_recedes_at_tail_and_fits_short_panes() {
        use super::fade_height;
        assert_eq!(fade_height(px(-1.), px(500.)), px(0.));
        assert_eq!(fade_height(px(0.), px(500.)), px(0.));
        assert_eq!(fade_height(px(9.), px(500.)), px(9.));
        assert_eq!(fade_height(px(300.), px(500.)), px(28.));
        assert_eq!(fade_height(px(300.), px(64.)), px(16.));
    }

    fn update_rows<T: PartialEq>(list: &ListState, old: &[T], new: &[T], added: usize) {
        super::update_rows(list, old, new, added, PartialEq::eq);
    }

    #[test]
    fn repeated_text_does_not_shift_the_reader_towards_a_new_reply() {
        use std::sync::Arc;
        let old = [Arc::new("same"), Arc::new("same"), Arc::new("same")];
        let mut new = vec![Arc::new("same")];
        new.extend_from_slice(&old);
        new.push(Arc::new("same"));
        let list = ListState::new(3, ListAlignment::Top, px(250.));
        list.scroll_to(ListOffset::default());
        assert_eq!(super::update_rows(&list, &old, &new, 1, Arc::ptr_eq), 1);
        assert_eq!(list.logical_scroll_top().item_ix, 1);
    }

    #[test]
    fn distant_anchor_survives_prepend_streaming_edit_and_append_in_one_frame() {
        let old = (200..50200).collect::<Vec<_>>();
        let mut new = (0..50201).collect::<Vec<_>>();
        new[200] = 0;
        new[201] = 0;
        new[50199] = 0;
        let list = ListState::new(old.len(), ListAlignment::Top, px(250.));
        list.scroll_to(ListOffset {
            item_ix: 30789,
            offset_in_item: px(13.),
        });
        update_rows(&list, &old, &new, 200);
        assert_eq!(list.item_count(), new.len());
        assert_eq!(
            list.logical_scroll_top(),
            ListOffset {
                item_ix: 30989,
                offset_in_item: px(13.)
            }
        );
        assert!(list.max_offset_for_scrollbar().y > px(50_000. * super::ESTIMATED_ROW_HEIGHT));
    }
    use gpui::{FollowMode, ListAlignment, ListOffset, ListState, px};

    #[test]
    fn prepending_a_page_keeps_the_same_position_within_a_message() {
        let list = ListState::new(3, ListAlignment::Top, px(250.));
        list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(18.),
        });
        update_rows(&list, &[3, 4, 5], &[1, 2, 3, 4, 5], 2);
        assert_eq!(
            list.logical_scroll_top(),
            ListOffset {
                item_ix: 3,
                offset_in_item: px(18.),
            }
        );
        assert!(!list.is_following_tail());
    }

    #[test]
    fn prepending_while_following_the_tail_keeps_it_live() {
        let list = ListState::new(2, ListAlignment::Top, px(250.));
        list.set_follow_mode(FollowMode::Tail);
        // The new page also extended the first row's group of tools.
        update_rows(&list, &[2, 3], &[1, 22, 3], 1);
        assert!(list.is_following_tail());
    }
}
