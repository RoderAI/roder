//! Navigation and paging belong to the attached thread, not the window.
use super::*;
use std::{cell::Cell, rc::Rc};

// Start the next fetch well before the reader reaches the first measured row.
const PREFETCH_ROWS: usize = 36;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Seek {
    #[default]
    None,
    Beginning,
    PreviousTurn,
}

#[derive(Default)]
pub(crate) struct History {
    pub turns: Arc<[usize]>,
    pub prepended_turns: usize,
    seek: Rc<Cell<Seek>>,
    // Several short turns can fit at the bottom. GPUI clamps their scroll
    // offsets to the same position, so keep the exact turn chosen by the user.
    target: Rc<Cell<Option<usize>>>,
    requested: Option<u64>,
    warmed: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Jump {
    Beginning,
    Previous,
    Next,
    Latest,
    Page(isize),
    Retry,
    Cancel,
}

fn previous(turns: &[usize], top: usize) -> Option<usize> {
    let before = turns.partition_point(|&i| i < top);
    before.checked_sub(1).map(|i| turns[i])
}

fn next(turns: &[usize], top: usize) -> Option<usize> {
    turns.get(turns.partition_point(|&i| i <= top)).copied()
}

impl History {
    pub(crate) fn targeted_turn(&self) -> Option<usize> {
        self.turns.binary_search(&self.target.get()?).ok()
    }

    fn frame(
        &mut self,
        list: &ListState,
        old: Option<&NativeViewState>,
        new: &NativeViewState,
        prepended: usize,
    ) {
        if old.is_none() {
            *self = Self::default();
            let seek = self.seek.clone();
            let target = self.target.clone();
            // This callback runs inside ListState's mutable borrow. Don't
            // query the list again until the following render.
            list.set_scroll_handler(move |_, _, _| {
                seek.set(Seek::None);
                target.set(None);
            });
        } else if let Some(row) = self.target.get() {
            if list.is_following_tail()
                && old.is_some_and(|o| new.messages.len() != o.messages.len() + prepended)
            {
                self.target.set(None);
            } else {
                self.target.set(Some(row + prepended));
            }
        }
        if old.is_none_or(|old| !Arc::ptr_eq(&old.messages, &new.messages)) {
            let indices = new
                .messages
                .iter()
                .enumerate()
                .filter_map(|(i, m)| (m.role == "You").then_some(i));
            if !self.turns.iter().copied().eq(indices.clone()) {
                self.turns = indices.collect();
            }
            if prepended > 0 {
                self.prepended_turns += self.turns.partition_point(|&i| i < prepended);
            }
        }
        if new.history_error.is_some() && !self.pending(new.history_revision) {
            self.seek.set(Seek::None);
        }
    }

    fn pending(&self, revision: u64) -> bool {
        self.requested == Some(revision)
    }

    fn needs_page(&self, top: usize, following: bool, fits: bool) -> bool {
        !self.warmed
            || self.seek.get() != Seek::None
            || fits
            || (!following && top <= PREFETCH_ROWS)
    }

    pub(crate) fn seeking(&self) -> bool {
        self.seek.get() != Seek::None
    }

    pub(crate) fn loading(&self, f: &NativeViewState) -> bool {
        f.history_loading || self.pending(f.history_revision)
    }
}

impl Tab {
    pub(super) fn update_transcript(
        &mut self,
        next: &NativeViewState,
        selection: Option<&mut crate::selection::Selection>,
    ) {
        let old = self
            .frame
            .as_deref()
            .filter(|old| old.thread_id == next.thread_id && old.backend == next.backend);
        let prepended = crate::conversation::update_list(&self.chat_scroll, old, next);
        self.surfaces
            .rebase(old.is_none(), prepended, next.messages.len());
        if old.is_none() {
            self.disclosures.clear();
        }
        if let Some(selection) = selection {
            if old.is_none() {
                selection.clear();
            } else {
                selection.prepend(prepended);
            }
        }
        self.history.frame(&self.chat_scroll, old, next, prepended);
    }

    fn request_older(&mut self, retry: bool) {
        let Some(f) = &self.frame else { return };
        if !f.older_history
            || f.thread_id != f.session_thread_id
            || self.history.loading(f)
            || (f.history_error.is_some() && !retry)
        {
            return;
        }
        if self
            .input
            .send(NativeInput::MoreHistory {
                thread: f.thread_id.clone(),
            })
            .is_ok()
        {
            self.history.warmed = true;
            self.history.requested = Some(f.history_revision);
        }
    }

    fn jump_to(&self, index: usize) {
        self.history.seek.set(Seek::None);
        self.history.target.set(Some(index));
        self.chat_scroll.scroll_to(ListOffset {
            item_ix: index.min(self.chat_scroll.item_count().saturating_sub(1)),
            offset_in_item: px(0.),
        });
    }

    pub(super) fn latest(&self) {
        self.history.target.set(None);
        self.history.seek.set(Seek::None);
        self.chat_scroll.set_follow_mode(FollowMode::Tail);
    }
}

impl Workspace {
    pub(crate) fn local_transcript_root(&self) -> Option<&std::path::Path> {
        let project = self.active_project_id();
        let target = &self.projects.iter().find(|p| p.id == project)?.target;
        match target {
            Target::Local(folder) if self.editor()?.remote_workspace.is_none() => Some(folder),
            _ => None,
        }
    }

    pub(super) fn prepare_transcript(&mut self) {
        if self.switcher.is_some() {
            return;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) else {
            return;
        };
        let Some(f) = &tab.frame else { return };
        if f.panel.is_some()
            || f.palette.is_some()
            || tab.error.is_some()
            || tab.chat_scroll.is_scrollbar_dragging()
        {
            return;
        }
        let scroll = &tab.chat_scroll;
        let top = scroll.logical_scroll_top().item_ix;
        if tab.history.seek.get() == Seek::PreviousTurn
            && let Some(index) = previous(&tab.history.turns, top)
        {
            tab.jump_to(index);
        }
        if !f.older_history {
            if tab.history.seeking() {
                tab.jump_to(0);
            }
            return;
        }
        let fits = f.messages.is_empty()
            || (scroll.viewport_bounds().size.height > px(0.)
                && scroll.max_offset_for_scrollbar().y == px(0.));
        if tab
            .history
            .needs_page(top, scroll.is_following_tail(), fits)
        {
            tab.request_older(false);
        }
    }

    pub(crate) fn cancel_history_jump(&self) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) {
            tab.history.seek.set(Seek::None);
            tab.history.target.set(None);
        }
    }

    pub(crate) fn jump_to_message(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) {
            tab.jump_to(index);
            cx.notify();
        }
    }

    pub(crate) fn jump_history(&mut self, jump: Jump, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) else {
            return;
        };
        let Some(f) = &tab.frame else { return };
        let top = tab.chat_scroll.logical_scroll_top();
        let turns = &tab.history.turns;
        let target = tab.history.target.get().or_else(|| {
            turns
                .last()
                .copied()
                .filter(|_| tab.chat_scroll.is_following_tail())
        });
        tab.history.seek.set(Seek::None);
        match jump {
            Jump::Latest => tab.latest(),
            Jump::Beginning if !f.older_history => tab.jump_to(0),
            Jump::Beginning => {
                tab.history.seek.set(Seek::Beginning);
                tab.request_older(true);
            }
            Jump::Previous => {
                let anchor =
                    target.unwrap_or(top.item_ix + usize::from(top.offset_in_item > px(1.)));
                if let Some(index) = previous(turns, anchor) {
                    tab.jump_to(index);
                } else if f.older_history {
                    tab.history.seek.set(Seek::PreviousTurn);
                    tab.request_older(true);
                } else {
                    tab.jump_to(0);
                }
            }
            Jump::Next => {
                if let Some(index) = next(turns, target.unwrap_or(top.item_ix)) {
                    tab.jump_to(index);
                } else {
                    tab.latest();
                }
            }
            Jump::Page(direction) => {
                tab.history.target.set(None);
                let page = (tab.chat_scroll.viewport_bounds().size.height - px(40.)).max(px(48.));
                tab.chat_scroll.scroll_by(page * direction as f32);
            }
            Jump::Retry => tab.request_older(true),
            Jump::Cancel => {}
        }
        cx.notify();
    }

    pub(super) fn history_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        let Some(frame) = self.editor() else {
            return false;
        };
        if !frame.mentions.is_empty() || !frame.suggestions.is_empty() {
            return false;
        }
        let jump = match k.key.as_str() {
            "escape"
                if self
                    .tabs
                    .iter()
                    .any(|t| t.id == self.active && t.history.seeking()) =>
            {
                Jump::Cancel
            }
            "home" if m.secondary(cx) => Jump::Beginning,
            "end" if m.secondary(cx) => Jump::Latest,
            "up" if m.secondary(cx) && m.alt => Jump::Previous,
            "down" if m.secondary(cx) && m.alt => Jump::Next,
            "pageup" if !m.shift => Jump::Page(-1),
            "pagedown" if !m.shift => Jump::Page(1),
            _ => return false,
        };
        self.jump_history(jump, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{History, Seek, next, previous};

    #[test]
    fn prefetch_starts_before_the_edge_and_coalesces_until_acknowledged() {
        let mut h = History::default();
        assert!(h.needs_page(159, true, false));
        h.warmed = true;
        h.requested = Some(5);
        assert!(h.pending(5));
        assert!(!h.pending(6));
        assert!(!h.needs_page(0, true, false));
        assert!(!h.needs_page(95, false, false));
        assert!(h.needs_page(30, false, false));
        assert!(h.needs_page(0, true, true));
        h.seek.set(Seek::Beginning);
        assert!(h.needs_page(9999, true, false));
    }

    #[test]
    fn explicit_turn_stays_selected_even_if_it_shares_the_last_screen() {
        let history = History {
            turns: vec![0, 4, 10, 15].into(),
            ..Default::default()
        };
        history.target.set(Some(10));
        assert_eq!(history.targeted_turn(), Some(2));
        assert_eq!(previous(&history.turns, 10), Some(4));
        history.target.set(None);
        assert_eq!(history.targeted_turn(), None);
    }

    #[test]
    fn turn_jumps_find_exact_neighbors_in_large_sparse_threads() {
        let turns = (0..100_000).map(|i| 4 * i + 2).collect::<Vec<_>>();
        assert_eq!(previous(&turns, 2), None);
        assert_eq!(previous(&turns, 100_002), Some(99_998));
        assert_eq!(next(&turns, 100_001), Some(100_002));
        assert_eq!(next(&turns, 399_998), None);
    }
}
