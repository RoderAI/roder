//! The native viewport owns its scroll anchor, independent of the terminal timeline.
use super::*;
use crate::theme::ChromeColors;

pub(super) fn navigation(
    state: &NativeViewState,
    scroll: &ListState,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    let mut bar = div()
        .flex()
        .items_center()
        .flex_none()
        .h(px(26.))
        .gap_2()
        .px_1()
        .text_color(colors.muted)
        .text_size(px(12.));
    if state.older_history {
        bar = bar.child(
            control("history", "Load earlier messages")
                .text_color(colors.ink)
                .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::MoreHistory))),
        );
    } else if scroll.logical_scroll_top().item_ix != 0 {
        let scroll = scroll.clone();
        bar = bar.child(
            control("history-first", "Jump to beginning").on_click(cx.listener(
                move |_, _, _, cx| {
                    scroll.scroll_to(ListOffset::default());
                    cx.notify();
                },
            )),
        );
    }
    let count = state.loaded_history_items;
    bar.child(label(
        "history-count",
        format!(
            "{count} saved {} loaded",
            if count == 1 { "item" } else { "items" }
        ),
    ))
}

pub(super) fn jump_to_latest(
    scroll: &ListState,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let scroll = scroll.clone();
    control("history-latest", "↓  Jump to latest")
        .aria_label("Jump to latest")
        .absolute()
        .bottom_4()
        .right_6()
        .occlude()
        .rounded_full()
        .shadow_md()
        .bg(colors.panel)
        .text_color(colors.ink)
        .border_1()
        .border_color(colors.border)
        .px_3()
        .on_click(cx.listener(move |_, _, _, cx| {
            scroll.set_follow_mode(FollowMode::Tail);
            cx.notify();
        }))
}

pub fn update_list(list: &ListState, previous: Option<&NativeViewState>, next: &NativeViewState) {
    let new = &next.messages;
    let Some(previous) = previous.filter(|p| p.thread_id == next.thread_id) else {
        list.reset(new.len());
        list.set_follow_mode(FollowMode::Tail);
        return;
    };
    let paged = previous.older_history && next.loaded_history_items > previous.loaded_history_items;
    update_rows(list, &previous.messages, new, paged);
}

fn update_rows<T: PartialEq>(list: &ListState, old: &[T], new: &[T], paged: bool) {
    if paged && !old.is_empty() && new.len() >= old.len() {
        // Splicing before the viewport advances GPUI's logical anchor by exactly
        // the number of new rows, retaining the pixel offset within the row.
        // Consecutive tools can merge into the first disclosure at the boundary.
        let added = new.len() - old.len();
        list.splice(0..0, added);
        if new.get(added) != old.first() {
            list.remeasure_items(added..added + 1);
        }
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

#[cfg(test)]
mod tests {
    use super::update_rows;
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
