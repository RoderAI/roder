use super::{Pixels, ROW, ScrollHandle, px};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Motion {
    thread: Option<String>,
    ids: Vec<u64>,
    flight: Option<Flight>,
}

struct Flight {
    start: Instant,
    first: usize,
    height: Pixels,
    scroll: Option<(Pixels, Pixels)>,
}

#[derive(Clone, Copy)]
pub(super) struct Lift {
    pub first: usize,
    pub progress: f32,
    pub height: Pixels,
}

impl Motion {
    pub fn clear(&mut self, thread: &str) {
        if self.thread.as_deref() != Some(thread) {
            self.thread = Some(thread.to_owned());
        }
        self.ids.clear();
        self.flight = None;
    }

    pub fn update(
        &mut self,
        thread: &str,
        rows: &[(u64, String)],
        height: Pixels,
        scroll: &ScrollHandle,
        animate: bool,
        now: Instant,
    ) -> Lift {
        let same_thread = self.thread.as_deref() == Some(thread);
        let offset = scroll.offset();
        if !same_thread || self.ids.iter().copied().ne(rows.iter().map(|r| r.0)) {
            let append = same_thread && self.appended(rows);
            let first = self.ids.len();
            let previous = self.flight.take();
            self.clear(thread);
            self.ids.extend(rows.iter().map(|r| r.0));
            if append {
                let old = height.min(px(ROW * first as f32));
                let following = previous.as_ref().is_some_and(|f| f.scroll.is_some())
                    || -offset.y >= scroll.max_offset().y - px(1.);
                self.flight = Some(Flight {
                    start: now,
                    first,
                    height: previous.map_or(old, |f| {
                        let t = ease(now.duration_since(f.start).as_secs_f32());
                        f.height + (old - f.height) * t
                    }),
                    scroll: following.then_some((offset.y, offset.y)),
                });
            }
        }
        let settled = Lift {
            first: rows.len(),
            progress: 1.,
            height,
        };
        let Some(flight) = &mut self.flight else {
            return settled;
        };
        let progress = if animate {
            ease(now.duration_since(flight.start).as_secs_f32())
        } else {
            1.
        };
        // Once the tray reaches its cap, continue the same movement by
        // scrolling its contents. Yield immediately to manual scrolling.
        if let Some((from, last)) = flight.scroll {
            if (offset.y - last).abs() > px(1.) {
                flight.scroll = None;
            } else {
                let end = (height - px(ROW * rows.len() as f32)).min(px(0.));
                let y = from + (end - from) * progress;
                scroll.set_offset(gpui::point(offset.x, y));
                flight.scroll = Some((from, y));
            }
        }
        if progress >= 1. {
            self.flight = None;
            return settled;
        }
        Lift {
            first: flight.first,
            progress,
            height: flight.height + (height - flight.height) * progress,
        }
    }

    fn appended(&self, rows: &[(u64, String)]) -> bool {
        rows.len() > self.ids.len() && self.ids.iter().zip(rows).all(|(id, row)| *id == row.0)
    }
}

fn ease(seconds: f32) -> f32 {
    let t = (seconds / 0.22).clamp(0., 1.);
    1. - (1. - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_appends_continue_from_the_visible_height_and_restores_do_not_lift() {
        let mut motion = Motion::default();
        let scroll = ScrollHandle::default();
        let start = Instant::now();
        let mid = start + std::time::Duration::from_millis(110);
        let rows = [(1, String::new()), (2, String::new())];
        motion.clear("a");
        let first = motion.update("a", &rows[..1], px(ROW), &scroll, true, start);
        assert_eq!(first.height, px(0.));
        let second = motion.update("a", &rows, px(2. * ROW), &scroll, true, mid);
        assert_eq!(second.height, px(ROW * 0.875));
        let reduced = motion.update("a", &rows, px(2. * ROW), &scroll, false, mid);
        assert_eq!(reduced.height, px(2. * ROW));
        let restored = motion.update("b", &rows, px(2. * ROW), &scroll, true, mid);
        assert_eq!(restored.progress, 1.);
    }

    #[test]
    fn only_new_tail_rows_lift() {
        let mut motion = Motion::default();
        let rows = [(4, String::new()), (2, String::new())];
        assert!(motion.appended(&rows[..1]));
        motion.ids.push(4);
        assert!(motion.appended(&rows));
        motion.ids.push(2);
        assert!(!motion.appended(&rows));
        assert!(!motion.appended(&rows[..1]));
        motion.ids.reverse();
        assert!(!motion.appended(&rows));
    }

    #[test]
    fn lift_eases_to_rest_without_overshooting() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(0.11), 0.875);
        assert_eq!(ease(0.22), 1.);
        assert_eq!(ease(1.), 1.);
    }
}
