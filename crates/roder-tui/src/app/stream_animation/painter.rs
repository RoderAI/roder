//! Finds newly streamed characters on the painted screen and hands them to the shader.
//!
//! Markdown changes the text and wrapping moves it, so positions are not tracked. Instead, each
//! message counts its visible characters and remembers when the newest ones appeared. Counting
//! back from the end of the painted message then matches them to cells. A frame that only advances
//! an effect therefore reuses the cached transcript.

use std::{collections::VecDeque, time::Instant};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};

use super::{
    super::Theme,
    STREAM_ANIMATION_FRAME_TIME,
    effects::{Glyph, Shader, StreamAnimation},
};

/// Text that arrives all at once still lands as a quick sweep instead of one flash.
const BURST_STEP: f32 = 1.0 / 1200.0;

const MAX_UNPAINTED: usize = 8;

#[derive(Debug)]
struct Track {
    item: usize,
    start: Instant,
    /// When characters were last added, in seconds after `start`.
    synced: f32,
    /// Visible characters in the message.
    total: usize,
    /// When each of the newest characters appeared, oldest first.
    births: VecDeque<f32>,
}

/// Messages with characters that have not settled yet.
#[derive(Debug, Default)]
pub(in crate::app) struct StreamEffects {
    tracks: Vec<Track>,
    /// Items that revealed text since the last render.
    revealed: Vec<usize>,
    now: Option<Instant>,
}

/// A message's lines in the transcript.
pub(in crate::app) struct MessageRows<'a> {
    pub lines: &'a [Line<'static>],
    /// The transcript row after each line.
    pub line_ends: &'a [usize],
    pub first_row: usize,
}

impl StreamEffects {
    /// Move the clock and forget characters that have settled.
    pub(in crate::app) fn tick(&mut self, now: Instant, animation: StreamAnimation) {
        self.now = Some(now);
        self.tracks.retain_mut(|track| {
            let settled = now.duration_since(track.start).as_secs_f32() - animation.settle_time();
            let count = track.births.partition_point(|birth| *birth <= settled);
            track.births.drain(..count);
            !track.births.is_empty()
        });
    }

    pub(in crate::app) fn is_active(&self) -> bool {
        !self.tracks.is_empty()
    }

    pub(in crate::app) fn clear(&mut self) {
        self.tracks.clear();
        self.revealed.clear();
    }

    pub(in crate::app) fn text_revealed(&mut self, item: usize) {
        if !self.revealed.contains(&item) {
            // A timeline that is never painted never takes these.
            if self.revealed.len() == MAX_UNPAINTED {
                self.revealed.remove(0);
            }
            self.revealed.push(item);
        }
    }

    pub(in crate::app) fn take_revealed(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.revealed)
    }

    pub(in crate::app) fn items_prepended(&mut self, count: usize) {
        for track in &mut self.tracks {
            track.item += count;
        }
        for item in &mut self.revealed {
            *item += count;
        }
    }

    pub(in crate::app) fn item_removed(&mut self, removed: usize) {
        self.tracks.retain(|track| track.item != removed);
        for track in &mut self.tracks {
            track.item -= usize::from(track.item > removed);
        }
        self.revealed.retain(|item| *item != removed);
        for item in &mut self.revealed {
            *item -= usize::from(*item > removed);
        }
    }

    /// Record that `revealed` more characters of a message are on screen as `lines`.
    pub(in crate::app) fn sync(&mut self, item: usize, revealed: usize, lines: &[Line<'_>]) {
        let now = *self.now.get_or_insert_with(Instant::now);
        let total = lines.iter().map(text_cells).sum::<usize>();
        let index = self.tracks.iter().position(|track| track.item == item);
        let index = index.unwrap_or_else(|| {
            self.tracks.push(Track {
                item,
                start: now,
                synced: 0.0,
                total: total.saturating_sub(revealed),
                births: VecDeque::new(),
            });
            self.tracks.len() - 1
        });
        let track = &mut self.tracks[index];
        // Closing a Markdown marker, such as the end of bold text, removes characters.
        let removed = track.total.saturating_sub(total);
        track
            .births
            .truncate(track.births.len().saturating_sub(removed));
        // A reflow can add characters that were not streamed just now.
        let added = total.saturating_sub(track.total).min(revealed);
        track.total = total;

        let time = now.duration_since(track.start).as_secs_f32();
        let frame = (time - track.synced).min(STREAM_ANIMATION_FRAME_TIME.as_secs_f32() * 2.0);
        track.synced = time;
        let step = (frame / added.max(1) as f32).max(BURST_STEP);
        let mut latest = track.births.back().copied().unwrap_or(f32::MIN);
        for remaining in (0..added).rev() {
            latest = latest.max(time - step * remaining as f32);
            track.births.push_back(latest);
        }
    }

    /// Paint over the transcript in `area`, which starts at transcript row `scroll`.
    pub(in crate::app) fn paint<'a>(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        scroll: usize,
        animation: StreamAnimation,
        theme: Theme,
        rows: impl Fn(usize) -> Option<MessageRows<'a>>,
    ) {
        let Some(now) = self.now.filter(|_| self.is_active()) else {
            return;
        };
        let shader = Shader::new(animation, theme, area.width);
        for track in &self.tracks {
            if let Some(rows) = rows(track.item) {
                let time = now.duration_since(track.start).as_secs_f32();
                paint_message(track, time, &shader, buffer, area, scroll, &rows);
            }
        }
    }
}

fn paint_message(
    track: &Track,
    time: f32,
    shader: &Shader,
    buffer: &mut Buffer,
    area: Rect,
    scroll: usize,
    rows: &MessageRows<'_>,
) {
    let bottom = scroll + usize::from(area.height);
    let mut index = track.total;
    let mut births = track.births.iter().rev();
    for (line_index, line) in rows.lines.iter().enumerate().rev() {
        let start = line_index
            .checked_sub(1)
            .map_or(rows.first_row, |previous| rows.line_ends[previous]);
        let end = rows.line_ends[line_index];
        if start >= bottom {
            let below = text_cells(line);
            index = index.saturating_sub(below);
            if below > 0 && births.nth(below - 1).is_none() {
                return;
            }
            continue;
        }
        // Part of a wrapped line is below the view, so its characters cannot be counted.
        if end > bottom || end <= scroll {
            return;
        }
        for row in (start.max(scroll)..end).rev() {
            let y = area.y + (row - scroll) as u16;
            let mut next_text = None;
            for x in (area.left()..area.right()).rev() {
                let cell = &mut buffer[(x, y)];
                if !is_text(cell.symbol()) {
                    continue;
                }
                let Some(birth) = births.next() else {
                    return;
                };
                let newest = index == track.total;
                index = index.saturating_sub(1);
                let glyph = Glyph {
                    index,
                    column: x - area.x,
                    row: row - rows.first_row,
                    age: time - birth,
                    time,
                };
                let width = Span::raw(cell.symbol()).width() as u16;
                shader.shade(cell, glyph);
                if next_text == Some(x + width + 1) {
                    shader.glow(&mut buffer[(x + width, y)], glyph.age);
                }
                next_text = Some(x);
                if newest {
                    paint_sparks(shader, buffer, glyph, x + width..area.right(), y);
                }
            }
        }
    }
}

fn paint_sparks(
    shader: &Shader,
    buffer: &mut Buffer,
    head: Glyph,
    columns: std::ops::Range<u16>,
    y: u16,
) {
    for (distance, x) in (1..=shader.reach()).zip(columns) {
        let cell = &mut buffer[(x, y)];
        if cell.symbol() != " " {
            return;
        }
        shader.spark(cell, head, distance);
    }
}

/// Table borders and side rails are not text: they stay still, and are not counted because
/// Markdown redraws them as a message grows.
fn is_text(symbol: &str) -> bool {
    symbol.chars().next().is_some_and(|ch| {
        ch > ' ' && !ch.is_whitespace() && !('\u{2500}'..='\u{259f}').contains(&ch)
    })
}

/// Cells of a painted line for which [`is_text`] holds.
fn text_cells(line: &Line<'_>) -> usize {
    let count = |span: &Span<'_>| {
        if span.content.is_ascii() {
            return span.content.bytes().filter(u8::is_ascii_graphic).count();
        }
        span.styled_graphemes(Style::default())
            .filter(|grapheme| is_text(grapheme.symbol) && Span::raw(grapheme.symbol).width() > 0)
            .count()
    };
    line.spans.iter().map(count).sum()
}

const PREVIEW: &str = "Uploads resume about two seconds after the server returns. \
    All 214 tests pass, so this is ready to ship.";
const PREVIEW_CHARS_PER_SECOND: f32 = 55.0;
const PREVIEW_PAUSE: f32 = 3.5;

/// Stream a sample sentence over and over, for the settings menu.
pub(in crate::app) fn paint_preview(
    buffer: &mut Buffer,
    area: Rect,
    animation: StreamAnimation,
    theme: Theme,
    seconds: f32,
) {
    let shader = Shader::new(animation, theme, area.width);
    let length = PREVIEW.len() as f32 / PREVIEW_CHARS_PER_SECOND + PREVIEW_PAUSE;
    let time = seconds % length;
    let (mut x, mut y) = (0, 0);
    let mut index = 0;
    let mut head = None;
    for word in PREVIEW.split_inclusive(' ') {
        if x + word.trim_end().len() as u16 > area.width {
            (x, y) = (0, y + 1);
        }
        for ch in word.chars() {
            let age = time - index as f32 / PREVIEW_CHARS_PER_SECOND;
            if age < 0.0 || y >= area.height {
                break;
            }
            let cell = &mut buffer[(area.x + x.min(area.width - 1), area.y + y)];
            if ch == ' ' {
                shader.glow(cell, age);
            } else {
                let glyph = Glyph {
                    index,
                    column: x,
                    row: y.into(),
                    age,
                    time,
                };
                cell.set_char(ch).set_style(theme.text());
                shader.shade(cell, glyph);
                head = Some((glyph, area.x + x + 1, area.y + y));
            }
            index += 1;
            x += 1;
        }
    }
    if let Some((glyph, x, y)) = head {
        paint_sparks(&shader, buffer, glyph, x..area.right(), y);
    }
}

#[cfg(test)]
#[path = "painter_tests.rs"]
mod tests;
