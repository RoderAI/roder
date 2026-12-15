use gpui::{FollowMode, ListState, Pixels, px};
use std::cell::Cell;

// Grow the inset only on deliberate scrolling at the end. A permanent spacer
// would also push new messages up when opening a thread or following output.
#[derive(Default)]
pub(crate) struct TailRoom {
    inset: Cell<Pixels>,
    limit: Cell<Pixels>,
}

impl TailRoom {
    pub(super) fn reset(&self) {
        self.inset.set(px(0.));
    }

    pub(crate) fn padding(&self, list: &ListState, pane: Pixels) -> Pixels {
        if !list.is_following_tail() || list.is_scrollbar_dragging() {
            self.reset();
        }
        let measured = list.viewport_bounds().size.height;
        self.resize(pane, if measured > px(0.) { measured } else { pane });
        self.inset.get()
    }

    fn resize(&self, pane: Pixels, viewport: Pixels) {
        let limit = (pane * 0.6).round().min((viewport - px(48.)).max(px(0.)));
        self.limit.set(limit);
        self.inset.set(self.inset.get().min(limit));
    }

    fn advance(&self, distance: Pixels) -> Pixels {
        let inset = (self.inset.get() + distance).clamp(px(0.), self.limit.get());
        self.inset.set(inset);
        inset
    }

    // The list handles wheel events first. When reversing through the inset,
    // keep following so the native scroll and the shrinking inset don't add up.
    pub(crate) fn wheel(&self, list: &ListState, distance: Pixels) {
        if distance != px(0.)
            && (self.inset.get() > px(0.) || list.is_following_tail())
            && self.advance(distance) > px(0.)
            && !list.is_following_tail()
        {
            list.set_follow_mode(FollowMode::Tail);
        }
    }

    pub(super) fn page(&self, list: &ListState, distance: Pixels) {
        if list.is_following_tail() && self.advance(distance) > px(0.) {
            return;
        }
        list.scroll_by(distance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_room_is_opt_in_reversible_and_clamped_on_resize() {
        let room = TailRoom::default();
        room.resize(px(800.), px(640.));
        assert_eq!(room.advance(px(0.)), px(0.));
        assert_eq!(room.advance(px(45.)), px(45.));
        assert_eq!(room.advance(px(900.)), px(480.));
        assert_eq!(room.advance(px(-100.)), px(380.));
        room.resize(px(400.), px(230.));
        assert_eq!(room.advance(px(0.)), px(182.));
        assert_eq!(room.advance(px(-300.)), px(0.));
    }

    #[test]
    fn only_the_live_tail_gains_room() {
        let list = ListState::new(8, gpui::ListAlignment::Top, px(0.));
        let room = TailRoom::default();
        assert_eq!(room.padding(&list, px(800.)), px(0.));
        room.wheel(&list, px(80.));
        assert_eq!(room.inset.get(), px(0.));
        list.set_follow_mode(FollowMode::Tail);
        room.page(&list, px(600.));
        assert_eq!(room.inset.get(), px(480.));
        list.pause_following_tail();
        room.wheel(&list, px(-80.));
        assert!(list.is_following_tail());
        assert_eq!(room.inset.get(), px(400.));
        room.reset();
        assert_eq!(room.inset.get(), px(0.));
    }
}
