use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum ScrollDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ScrollSettings {
    pub acceleration_enabled: bool,
    pub fixed_rows_per_tick: f32,
    /// Glide to the new position instead of jumping there.
    pub smooth: bool,
}

impl Default for ScrollSettings {
    fn default() -> Self {
        Self {
            acceleration_enabled: true,
            fixed_rows_per_tick: 10.0,
            smooth: true,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct ScrollAccelState {
    settings: ScrollSettings,
    last_tick: Option<Instant>,
    last_direction: Option<ScrollDirection>,
    velocity: f32,
    /// Rows the wheel asked for that are not on screen yet. Negative is up.
    pending: isize,
    last_frame: Option<Instant>,
}

impl Default for ScrollAccelState {
    fn default() -> Self {
        Self::new(ScrollSettings::default())
    }
}

impl ScrollAccelState {
    const IDLE_RESET: Duration = Duration::from_millis(160);
    const MAX_MULTIPLIER: f32 = 2.4;
    pub(super) const FRAME: Duration = Duration::from_millis(16);
    /// Time in which a glide covers about two thirds of what is left.
    const GLIDE: Duration = Duration::from_millis(50);

    pub(super) fn new(settings: ScrollSettings) -> Self {
        Self {
            settings,
            last_tick: None,
            last_direction: None,
            velocity: settings.fixed_rows_per_tick,
            pending: 0,
            last_frame: None,
        }
    }

    /// Take a wheel event. [`Self::advance`] turns it into movement.
    pub(super) fn wheel(&mut self, direction: ScrollDirection, now: Instant) {
        let rows = self.tick(direction, now);
        let rows = match direction {
            ScrollDirection::Down => rows,
            ScrollDirection::Up => -rows,
        };
        if self.pending == 0 && self.next_frame_in(now).is_zero() {
            self.last_frame = None;
        }
        // Turning around takes effect at once.
        if self.pending.signum() == -rows.signum() {
            self.pending = 0;
        }
        self.pending = self.pending.saturating_add(rows);
    }

    /// Signed rows to move now. Zero until the next frame is due, so a burst
    /// of wheel events costs one redraw per frame, not one per event.
    pub(super) fn advance(&mut self, now: Instant) -> isize {
        if self.pending == 0 || !self.next_frame_in(now).is_zero() {
            return 0;
        }
        let rows = if self.settings.smooth {
            // Follow real time, so a slow terminal takes bigger steps
            // rather than falling behind.
            let elapsed = self
                .last_frame
                .map_or(Self::FRAME, |last| now.saturating_duration_since(last));
            let share = 1.0 - (-elapsed.as_secs_f32() / Self::GLIDE.as_secs_f32()).exp();
            let step = (self.pending.unsigned_abs() as f32 * share)
                .round()
                .max(1.0) as isize;
            step.min(self.pending.saturating_abs()) * self.pending.signum()
        } else {
            self.pending
        };
        self.pending -= rows;
        self.last_frame = Some(now);
        rows
    }

    /// Time until [`Self::advance`] has something to do.
    pub(super) fn next_frame(&self, now: Instant) -> Option<Duration> {
        (self.pending != 0).then(|| self.next_frame_in(now))
    }

    fn next_frame_in(&self, now: Instant) -> Duration {
        self.last_frame.map_or(Duration::ZERO, |last| {
            Self::FRAME.saturating_sub(now.saturating_duration_since(last))
        })
    }

    fn tick(&mut self, direction: ScrollDirection, now: Instant) -> isize {
        let rows = if self.settings.acceleration_enabled {
            self.accelerated_rows(direction, now)
        } else {
            self.settings.fixed_rows_per_tick
        };
        rows.round().max(1.0).min(isize::MAX as f32) as isize
    }

    pub(super) fn reset(&mut self) {
        self.last_tick = None;
        self.last_direction = None;
        self.velocity = self.settings.fixed_rows_per_tick;
        self.pending = 0;
    }

    fn accelerated_rows(&mut self, direction: ScrollDirection, now: Instant) -> f32 {
        let base = self.settings.fixed_rows_per_tick.max(1.0);
        let max = base * Self::MAX_MULTIPLIER;
        let elapsed = self
            .last_tick
            .map(|last| now.saturating_duration_since(last));
        let direction_changed = self.last_direction.is_some_and(|last| last != direction);

        if direction_changed || elapsed.is_none_or(|dt| dt > Self::IDLE_RESET) {
            self.velocity = base;
        } else if let Some(dt) = elapsed {
            let idle_ms = Self::IDLE_RESET.as_millis() as f32;
            let dt_ms = dt.as_secs_f32() * 1000.0;
            let quickness = ((idle_ms - dt_ms) / idle_ms).clamp(0.0, 1.0);
            // Repeated trackpad/wheel events inside the reset window ramp up
            // quickly, while slow discrete ticks stay at the precise base step.
            self.velocity = (self.velocity + base * quickness * 0.35).min(max);
        }

        self.last_tick = Some(now);
        self.last_direction = Some(direction);
        self.velocity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows moved in each frame until the glide ends.
    fn glide(accel: &mut ScrollAccelState, mut now: Instant) -> Vec<isize> {
        let mut steps = Vec::new();
        while accel.next_frame(now).is_some() {
            steps.push(accel.advance(now));
            now += ScrollAccelState::FRAME;
        }
        steps
    }

    #[test]
    fn a_wheel_event_glides_the_full_distance_and_slows_down() {
        let mut accel = ScrollAccelState::default();
        let start = Instant::now();
        accel.wheel(ScrollDirection::Up, start);
        let steps = glide(&mut accel, start);
        assert_eq!(steps.iter().sum::<isize>(), -10);
        assert!((5..=10).contains(&steps.len()), "{steps:?}");
        assert!(steps.iter().all(|rows| *rows < 0), "{steps:?}");
        assert!(steps.is_sorted(), "must only slow down: {steps:?}");
    }

    #[test]
    fn a_burst_moves_once_per_frame_and_turns_around_at_once() {
        let mut accel = ScrollAccelState::default();
        let start = Instant::now();
        accel.wheel(ScrollDirection::Down, start);
        assert!(accel.advance(start) > 0);
        let soon = start + Duration::from_millis(5);
        for _ in 0..20 {
            accel.wheel(ScrollDirection::Down, soon);
            assert_eq!(accel.advance(soon), 0);
        }
        assert_eq!(accel.next_frame(soon), Some(Duration::from_millis(11)));
        accel.wheel(ScrollDirection::Up, soon);
        let steps = glide(&mut accel, start + ScrollAccelState::FRAME);
        assert_eq!(steps.iter().sum::<isize>(), -10);
    }

    #[test]
    fn without_smooth_scrolling_the_distance_is_covered_in_one_step() {
        let mut accel = ScrollAccelState::new(ScrollSettings {
            smooth: false,
            ..ScrollSettings::default()
        });
        let start = Instant::now();
        accel.wheel(ScrollDirection::Down, start);
        assert_eq!(glide(&mut accel, start), [10]);
    }

    #[test]
    fn acceleration_is_enabled_by_default() {
        assert!(ScrollSettings::default().acceleration_enabled);
    }

    #[test]
    fn fixed_speed_ignores_rapid_ticks() {
        let start = Instant::now();
        let mut accel = ScrollAccelState::new(ScrollSettings {
            acceleration_enabled: false,
            fixed_rows_per_tick: 7.0,
            smooth: true,
        });

        assert_eq!(accel.tick(ScrollDirection::Down, start), 7);
        assert_eq!(
            accel.tick(ScrollDirection::Down, start + Duration::from_millis(10)),
            7
        );
    }

    #[test]
    fn macos_style_scroll_accelerates_then_resets_after_idle() {
        let start = Instant::now();
        let mut accel = ScrollAccelState::new(ScrollSettings {
            acceleration_enabled: true,
            fixed_rows_per_tick: 10.0,
            smooth: true,
        });

        let first = accel.tick(ScrollDirection::Down, start);
        let second = accel.tick(ScrollDirection::Down, start + Duration::from_millis(20));
        let third = accel.tick(ScrollDirection::Down, start + Duration::from_millis(40));
        let after_idle = accel.tick(ScrollDirection::Down, start + Duration::from_millis(300));

        assert_eq!(first, 10);
        assert!(second > first);
        assert!(third >= second);
        assert_eq!(after_idle, first);
    }

    #[test]
    fn direction_change_resets_acceleration() {
        let start = Instant::now();
        let mut accel = ScrollAccelState::new(ScrollSettings {
            acceleration_enabled: true,
            fixed_rows_per_tick: 10.0,
            smooth: true,
        });

        let first = accel.tick(ScrollDirection::Down, start);
        let accelerated = accel.tick(ScrollDirection::Down, start + Duration::from_millis(20));
        let reversed = accel.tick(ScrollDirection::Up, start + Duration::from_millis(40));

        assert!(accelerated > first);
        assert_eq!(reversed, first);
    }
}
