//! Steps wheel scrolling in every view that glides.

use super::*;

impl<C: AppClient> TuiApp<C> {
    /// Show the wheel movement due by `now`. Returns whether anything moved.
    pub(super) fn advance_scroll(&mut self, now: Instant) -> bool {
        let rows = self.timeline.advance_scroll(now);
        if rows < 0 && self.timeline.scroll_offset() == 0 {
            // Do not run on through the page this may load.
            self.timeline.stop_scroll();
            self.load_older_resume_history();
        }
        let mut moved = rows != 0;
        if let Some(modal) = &mut self.tool_detail_modal {
            moved |= modal.advance_scroll(now);
        }
        for timeline in [
            self.side_chat.scrolling_timeline(),
            self.agent_activity.scrolling_timeline(),
        ]
        .into_iter()
        .flatten()
        {
            moved |= timeline.advance_scroll(now) != 0;
        }
        moved
    }

    /// Time until the next scroll frame, while a view is gliding.
    pub(super) fn next_scroll_frame(&mut self, now: Instant) -> Option<Duration> {
        [
            self.timeline.next_scroll_frame(now),
            self.tool_detail_modal
                .as_ref()
                .and_then(|modal| modal.next_scroll_frame(now)),
            self.side_chat
                .scrolling_timeline()
                .and_then(|timeline| timeline.next_scroll_frame(now)),
            self.agent_activity
                .scrolling_timeline()
                .and_then(|timeline| timeline.next_scroll_frame(now)),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}
