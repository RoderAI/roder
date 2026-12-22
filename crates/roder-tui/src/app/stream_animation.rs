//! Streamed text: how fast it is revealed, and how new characters look while they settle.

#[cfg(test)]
mod bench;
mod effects;
mod painter;

use std::time::{Duration, Instant};

pub(in crate::app) use effects::StreamAnimation;
pub(super) use painter::{MessageRows, StreamEffects, paint_preview};

/// Default time budget for a calm one-line reveal. Tune this to make streamed
/// assistant text feel slower or faster without touching the catch-up policy.
pub(super) const STREAM_ANIMATION_TIME: Duration = Duration::from_millis(620);
pub(super) const STREAM_ANIMATION_FRAME_TIME: Duration = Duration::from_millis(33);

const STREAM_MIN_LINE_ANIMATION_TIME: Duration = Duration::from_millis(380);
const STREAM_CATCH_UP_BUFFER_CHARS: usize = 240;
const STREAM_BURST_BUFFER_CHARS: usize = 960;

/// Paces the reveal of text that arrives in uneven chunks.
#[derive(Debug, Clone, Default)]
pub(super) struct StreamAnimator {
    full_text: String,
    /// Bytes of `full_text` on screen, always at a character boundary.
    visible_bytes: usize,
    /// Characters still waiting to be revealed.
    buffered_chars: usize,
    /// Characters revealed since [`Self::take_revealed`].
    revealed: usize,
    last_tick: Option<Instant>,
    last_delta_at: Option<Instant>,
    char_credit: f32,
}

impl StreamAnimator {
    pub(super) fn push_delta(&mut self, delta: &str, now: Instant) {
        if delta.is_empty() {
            return;
        }
        self.full_text.push_str(delta);
        self.buffered_chars += delta.chars().count();
        self.last_delta_at = Some(now);
        if self.last_tick.is_none() {
            self.last_tick = Some(now);
        }
    }

    pub(super) fn set_full_text(&mut self, text: String) {
        *self = Self {
            visible_bytes: text.len(),
            full_text: text,
            ..Self::default()
        };
    }

    pub(super) fn sync_to_text(&mut self, text: &str) {
        if self.full_text == text {
            return;
        }
        self.set_full_text(text.to_string());
    }

    pub(super) fn flush(&mut self) -> bool {
        let was_animating = self.is_animating();
        self.reveal(self.buffered_chars);
        self.char_credit = 0.0;
        self.last_tick = None;
        was_animating
    }

    /// Returns true when more text became visible.
    pub(super) fn tick(&mut self, now: Instant, width: u16) -> bool {
        let elapsed = self
            .last_tick
            .replace(now)
            .map(|last| now.saturating_duration_since(last))
            .unwrap_or_default();
        if self.buffered_chars == 0 {
            self.char_credit = 0.0;
            return false;
        }
        self.char_credit += elapsed.as_secs_f32() * chars_per_second(self.buffered_chars, width);
        let mut reveal = self.char_credit.floor() as usize;
        if reveal == 0
            && elapsed > Duration::ZERO
            && self.last_delta_at.is_some_and(|last_delta| {
                now.saturating_duration_since(last_delta) >= STREAM_ANIMATION_TIME
            })
        {
            reveal = 1;
        }
        let reveal = reveal.min(self.buffered_chars);
        self.char_credit -= reveal as f32;
        self.reveal(reveal);
        reveal > 0
    }

    fn reveal(&mut self, count: usize) {
        let hidden = &self.full_text[self.visible_bytes..];
        self.visible_bytes += hidden
            .char_indices()
            .nth(count)
            .map_or(hidden.len(), |(end, _)| end);
        self.buffered_chars -= count;
        self.revealed += count;
    }

    pub(super) fn visible_text(&self) -> &str {
        &self.full_text[..self.visible_bytes]
    }

    /// Characters revealed since the last call, for [`StreamEffects::sync`].
    pub(super) fn take_revealed(&mut self) -> usize {
        std::mem::take(&mut self.revealed)
    }

    pub(super) fn is_animating(&self) -> bool {
        self.buffered_chars > 0
    }
}

fn chars_per_second(buffered_chars: usize, width: u16) -> f32 {
    let line_chars = usize::from(width).max(1);
    let minimum_line_rate = line_chars as f32 / STREAM_MIN_LINE_ANIMATION_TIME.as_secs_f32();
    let base_rate = line_chars as f32 / STREAM_ANIMATION_TIME.as_secs_f32();
    if buffered_chars >= STREAM_BURST_BUFFER_CHARS {
        minimum_line_rate * 4.0
    } else if buffered_chars >= STREAM_CATCH_UP_BUFFER_CHARS {
        minimum_line_rate * 2.0
    } else {
        base_rate.max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_revealed_at_a_steady_pace_on_character_boundaries() {
        let start = Instant::now();
        let mut animator = StreamAnimator::default();
        animator.push_delta("h\u{e9}llo w\u{f6}rld \u{1f98a}", start);
        assert_eq!(animator.visible_text(), "");
        let mut now = start;
        let mut last = 0;
        while animator.is_animating() {
            now += STREAM_ANIMATION_FRAME_TIME;
            animator.tick(now, 80);
            assert!(animator.visible_text().len() >= last);
            last = animator.visible_text().len();
        }
        assert_eq!(animator.visible_text(), "h\u{e9}llo w\u{f6}rld \u{1f98a}");
        assert_eq!(animator.take_revealed(), 13);
        assert_eq!(animator.take_revealed(), 0);
        assert!(!animator.tick(now + STREAM_ANIMATION_TIME, 80));
    }

    #[test]
    fn a_flush_reveals_the_rest_and_replaced_text_is_not_new() {
        let start = Instant::now();
        let mut animator = StreamAnimator::default();
        animator.push_delta("streamed", start);
        assert!(animator.flush());
        assert!(!animator.flush());
        assert_eq!(animator.visible_text(), "streamed");
        assert_eq!(animator.take_revealed(), 8);
        animator.sync_to_text("loaded from history");
        assert_eq!(animator.visible_text(), "loaded from history");
        assert_eq!(animator.take_revealed(), 0);
        animator.push_delta(" more", start);
        assert_eq!(animator.visible_text(), "loaded from history");
    }

    #[test]
    fn a_growing_backlog_is_revealed_faster() {
        assert!(chars_per_second(300, 80) > chars_per_second(20, 80));
        assert!(chars_per_second(2_000, 80) > chars_per_second(300, 80));
    }
}
