//! The native viewport owns its scroll anchor, independent of the terminal timeline.
use super::*;
use crate::theme::ChromeColors;
use crate::typography;

use crate::icons::{self, Icon, Tip};
use crate::workspace::{History, Jump};
use std::sync::Arc;

mod rail;
mod scrollbar;

const ESTIMATED_ROW_HEIGHT: f32 = 86.;

pub(super) fn viewport(
    list: impl IntoElement,
    frame: Arc<NativeViewState>,
    history: &History,
    scroll: &ListState,
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(list)
        .child(scrollbar::view(
            &frame.thread_id,
            scroll,
            colors,
            window,
            cx,
        ))
        .child(rail::view(frame, history, scroll, colors, window, cx))
}

pub(super) fn navigation(
    state: &NativeViewState,
    history: &History,
    scroll: &ListState,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    let action = |id: &'static str,
                  icon,
                  name: &'static str,
                  keys: &'static str,
                  tip: &'static str,
                  jump| {
        icons::button(id, icon, name, format!("{name}  {tip}"), colors)
            .aria_keyshortcuts(keys)
            .size(px(24.))
            .on_click(cx.listener(move |app, _, _, cx| app.jump_history(jump, cx)))
    };
    let mut bar = div()
        .flex()
        .items_center()
        .min_w_0()
        .h(px(28.))
        .gap(px(2.))
        .text_color(colors.muted)
        .text_size(px(typography::SMALL));
    if history.seeking() {
        return bar
            .child(action(
                "history-cancel",
                Icon::Close,
                "Cancel jump",
                "Escape",
                "Esc",
                Jump::Cancel,
            ))
            .child(label("history-progress", "Loading earlier messages…".into()).truncate());
    }
    bar = bar.child(action(
        "history-first",
        Icon::First,
        "Jump to beginning",
        "Meta+Home",
        "⌘Home",
        Jump::Beginning,
    ));
    if let Some(error) = state
        .history_error
        .clone()
        .filter(|_| !history.loading(state))
    {
        return bar.child(
            control("history-retry", "Retry history")
                .tooltip(move |_, cx| cx.new(|_| Tip(error.clone(), colors)).into())
                .on_click(cx.listener(|app, _, _, cx| app.jump_history(Jump::Retry, cx))),
        );
    }
    let total = history.turns.len();
    if total > 1 {
        let current = history
            .targeted_turn()
            .unwrap_or_else(|| rail::current(&history.turns, scroll))
            + 1;
        let suffix = if state.older_history { " loaded" } else { "" };
        bar = bar
            .child(action(
                "history-prev",
                Icon::Up,
                "Previous turn",
                "Meta+Alt+ArrowUp",
                "⌘⌥↑",
                Jump::Previous,
            ))
            .child(
                label("history-count", format!("Turn {current} / {total}{suffix}"))
                    .truncate()
                    .mx_1(),
            )
            .child(action(
                "history-next",
                Icon::Down,
                "Next turn",
                "Meta+Alt+ArrowDown",
                "⌘⌥↓",
                Jump::Next,
            ));
    }
    if history.loading(state) {
        bar = bar.child(label("history-loading", "Loading…".into()).truncate());
    }
    bar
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
            "history-latest", Icon::Down, "Jump to latest", "Jump to latest  ⌘End", colors,
        )
        .aria_keyshortcuts("Meta+End")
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

pub fn update_list(
    list: &ListState,
    previous: Option<&NativeViewState>,
    next: &NativeViewState,
) -> usize {
    let new = &next.messages;
    let Some(previous) = previous else {
        list.reset_with_uniform_height(new.len(), px(ESTIMATED_ROW_HEIGHT));
        list.set_follow_mode(FollowMode::Tail);
        return 0;
    };
    if Arc::ptr_eq(&previous.messages, new) {
        return 0;
    }
    let paged = previous.older_history && next.loaded_history_items > previous.loaded_history_items;
    update_rows(list, &previous.messages, new, paged, Arc::ptr_eq)
}

fn update_rows<T: PartialEq>(
    list: &ListState,
    old: &[T],
    new: &[T],
    paged: bool,
    identical: impl Fn(&T, &T) -> bool,
) -> usize {
    // A coalesced frame may contain both a history prepend and new live
    // replies. The second existing row survives a merged first tool group.
    let delta = new.len().saturating_sub(old.len());
    let added = if paged && !old.is_empty() && new.len() >= old.len() {
        let anchor = usize::from(old.len() > 1);
        let candidates = (0..=delta).rev();
        candidates
            .clone()
            .find(|&i| identical(&new[i + anchor], &old[anchor]))
            .or_else(|| {
                candidates
                    .into_iter()
                    .find(|&i| new[i + anchor] == old[anchor])
            })
            .unwrap_or(delta)
    } else {
        0
    };
    if added > 0 {
        // GPUI advances the logical anchor and preserves the intra-row offset.
        list.splice(0..0, added);
    }
    let suffix = &new[added..];
    let same = |a: &T, b: &T| identical(a, b) || a == b;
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
        list.clone()
            .with_uniform_item_height(px(ESTIMATED_ROW_HEIGHT));
    }
    added
}

#[cfg(test)]
mod tests {
    fn update_rows<T: PartialEq>(list: &ListState, old: &[T], new: &[T], paged: bool) {
        super::update_rows(list, old, new, paged, PartialEq::eq);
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
        assert_eq!(super::update_rows(&list, &old, &new, true, Arc::ptr_eq), 1);
        assert_eq!(list.logical_scroll_top().item_ix, 1);
    }

    #[test]
    fn distant_anchor_survives_prepend_streaming_edit_and_append_in_one_frame() {
        let old = (200..50200).collect::<Vec<_>>();
        let mut new = (0..50201).collect::<Vec<_>>();
        new[200] = 0;
        new[50199] = 0;
        let list = ListState::new(old.len(), ListAlignment::Top, px(250.));
        list.scroll_to(ListOffset {
            item_ix: 30789,
            offset_in_item: px(13.),
        });
        update_rows(&list, &old, &new, true);
        assert_eq!(list.item_count(), new.len());
        assert_eq!(
            list.logical_scroll_top(),
            ListOffset {
                item_ix: 30989,
                offset_in_item: px(13.)
            }
        );
        assert!(list.max_offset_for_scrollbar().y > px(4_000_000.));
    }
    use gpui::{FollowMode, ListAlignment, ListOffset, ListState, px};

    #[test]
    fn prepending_a_page_keeps_the_same_position_within_a_message() {
        let list = ListState::new(3, ListAlignment::Top, px(250.));
        list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(18.),
        });
        update_rows(&list, &[3, 4, 5], &[1, 2, 3, 4, 5], true);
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
        update_rows(&list, &[2, 3], &[1, 22, 3], true);
        assert!(list.is_following_tail());
    }
}
