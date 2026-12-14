use super::Row;
use gpui::{ListState, Pixels, Window, px};
use std::{sync::Arc, time::Instant};

#[derive(Clone)]
pub(crate) struct Fold {
    pub reply: usize,
    pub items: Arc<[(usize, Pixels, Pixels)]>,
    pub height: Pixels,
    pub manual: bool,
    pub remaining: f32,
    pub glow: f32,
    start: Instant,
    header: usize,
}

fn closing(old: &[Row], new: &[Row]) -> Option<(usize, usize, bool)> {
    let index = old.iter().zip(new).position(|(a, b)| a != b)?;
    let Row::Progress {
        prompt,
        reply,
        open: false,
    } = new[index]
    else {
        return None;
    };
    match old[index] {
        Row::Progress {
            reply: id,
            open: true,
            ..
        } if id == reply => Some((index, reply, true)),
        Row::Message(i) if i > prompt && i < reply => Some((index, reply, false)),
        _ => None,
    }
}

fn timing(seconds: f32) -> (f32, f32) {
    let t = (seconds / 0.28).clamp(0., 1.);
    let remaining = (1. - t).powi(3) * (1. + 3. * t);
    let glow = (1. - ((seconds - 0.2) / 0.36).clamp(0., 1.)).powi(2);
    (remaining, glow)
}

impl Fold {
    pub fn capture(list: &ListState, old: &[Row], new: &[Row]) -> Option<Self> {
        let (header, reply, manual) = closing(old, new)?;
        let viewport = list.viewport_bounds();
        let first = (header + usize::from(manual)).max(list.logical_scroll_top().item_ix);
        let mut items = Vec::new();
        let mut height = px(0.);
        // Only retain measured work on screen, never a whole virtualized turn.
        for (index, row) in old.iter().enumerate().skip(first) {
            let Row::Message(i) = *row else { break };
            if i >= reply {
                break;
            }
            let Some(bounds) = list.bounds_for_item(index) else {
                break;
            };
            if bounds.top() >= viewport.bottom() {
                break;
            }
            let j = new.partition_point(|r| r.source() < i);
            if new.get(j) == Some(row) {
                continue;
            }
            let visible = bounds.intersect(&viewport).size.height;
            if visible > px(0.) {
                items.push((i, visible, (viewport.top() - bounds.top()).max(px(0.))));
                height += visible;
            }
        }
        if items.is_empty() {
            return None;
        }
        Some(Self {
            header,
            manual,
            reply,
            items: items.into(),
            height,
            remaining: 1.,
            glow: 1.,
            start: Instant::now(),
        })
    }

    pub fn invalidate(&self, list: &ListState) {
        list.remeasure_items(self.header..self.header + 1);
    }

    pub fn tick(
        &mut self,
        rows: &[Row],
        list: &ListState,
        window: &mut Window,
        reduced: bool,
    ) -> bool {
        if !matches!(rows.get(self.header), Some(Row::Progress { reply, open: false, .. }) if *reply == self.reply)
        {
            return false;
        }
        let shrinking = self.remaining > 0.;
        (self.remaining, self.glow) = timing(self.start.elapsed().as_secs_f32());
        if shrinking {
            self.invalidate(list);
        }
        if reduced || self.glow == 0. || list.is_scrollbar_dragging() {
            return false;
        }
        window.request_animation_frame();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Row::*, closing, timing};

    #[test]
    fn detects_auto_and_manual_close_but_not_expand_or_restore() {
        let header = |open| Progress {
            prompt: 0,
            reply: 2,
            open,
        };
        let live = [Message(0), Message(1), Message(2)];
        let open = [Message(0), header(true), Message(1), Message(2)];
        let closed = [Message(0), header(false), Message(2)];
        assert_eq!(closing(&live, &closed), Some((1, 2, false)));
        assert_eq!(closing(&open, &closed), Some((1, 2, true)));
        assert_eq!(closing(&closed, &open), None);
        assert_eq!(closing(&[], &closed), None);
        assert_eq!(closing(&closed, &closed), None);
    }

    #[test]
    fn highlight_outlasts_the_collapse() {
        assert_eq!(timing(0.), (1., 1.));
        assert!((0.0..1.).contains(&timing(0.12).0));
        assert_eq!(timing(0.28).0, 0.);
        assert!(timing(0.28).1 > 0.);
        assert_eq!(timing(0.6), (0., 0.));
    }
}
