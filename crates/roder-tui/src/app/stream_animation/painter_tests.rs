//! Compares every animated frame with the same transcript painted plainly.

use std::time::Duration;

use ratatui::{
    buffer::Cell,
    widgets::{Paragraph, Widget, Wrap},
};

use super::super::super::{
    TimelineSettings, scroll_accel::ScrollSettings, tool_timeline::TimelineState,
};
use super::*;

const REPLY: &str = "I found **the cause**. See [the docs](https://example.com/a) for `reset()`.\n\n\
    - **Before:** ten minutes, 狐 and 🦊 included\n- After: two seconds\n\n\
    | Case | Wait |\n|---|---|\n| outage | 10 min |\n| fixed | 2 s |\n\n\
    ```rust\nfn main() { println!(\"done\"); }\n```\n\nThat is all of it, and all tests pass.";

struct Screen {
    timeline: TimelineState,
    theme: Theme,
    area: Rect,
}

impl Screen {
    fn new(animation: StreamAnimation, area: Rect) -> Self {
        let settings = TimelineSettings {
            stream_animation: animation,
            ..TimelineSettings::default()
        };
        let mut theme = Theme::for_dark_background(true);
        theme.true_color = true;
        Self {
            timeline: TimelineState::new(ScrollSettings::default(), settings),
            theme,
            area,
        }
    }

    fn draw(&mut self) -> Buffer {
        let area = self.area;
        let mut buffer = Buffer::empty(area);
        let (render, links) = self.timeline.render_with_links(self.theme, area, 0);
        Paragraph::new(render.text)
            .style(self.theme.text())
            .scroll((render.text_scroll, 0))
            .wrap(Wrap { trim: false })
            .render(area, &mut buffer);
        links.extract(&mut buffer, area, &mut Default::default());
        self.timeline
            .paint_stream_effects(&mut buffer, area, self.theme);
        buffer
    }
}

/// Cells in reading order, as `(plain, animated)`.
fn cells<'a>(
    plain: &'a Buffer,
    animated: &'a Buffer,
) -> impl Iterator<Item = (&'a Cell, &'a Cell)> {
    plain.content.iter().zip(&animated.content)
}

#[test]
fn only_the_newest_text_differs_from_a_plain_transcript_and_it_settles() {
    for animation in StreamAnimation::ALL {
        for (width, height) in [(90, 40), (28, 12), (9, 6)] {
            let area = Rect::new(2, 1, width, height);
            let mut plain = Screen::new(StreamAnimation::Off, area);
            let mut animated = Screen::new(animation, area);
            let mut now = Instant::now();
            let mut chars = REPLY.chars().peekable();
            let mut differed = false;
            for screen in [&mut plain, &mut animated] {
                screen.timeline.push_user("why?");
            }
            while chars.peek().is_some() || animated.timeline.has_streaming_animation() {
                let chunk = chars.by_ref().take(5).collect::<String>();
                now += STREAM_ANIMATION_FRAME_TIME;
                let mut revealed = false;
                let [plain, painted] = [&mut plain, &mut animated].map(|screen| {
                    let timeline = &mut screen.timeline;
                    timeline.push_assistant_delta_streaming_at(&chunk, None, now);
                    revealed = timeline.tick_streaming_animation(now, width);
                    screen.draw()
                });
                let settling = animated
                    .timeline
                    .stream_effects_for_test()
                    .tracks
                    .iter()
                    .map(|track| track.births.len())
                    .sum::<usize>();
                let changed = cells(&plain, &painted)
                    .filter(|(plain, _)| is_text(plain.symbol()))
                    .map(|(plain, painted)| plain != painted)
                    .collect::<Vec<_>>();
                let settled = changed.len().saturating_sub(settling);
                assert!(!changed[..settled].contains(&true), "{animation:?}");
                if revealed && settling > 0 {
                    assert_eq!(changed.last(), Some(&true), "{animation:?}");
                    differed = true;
                }
                for (plain, painted) in cells(&plain, &painted) {
                    if !is_text(plain.symbol()) && plain.symbol() != " " {
                        assert_eq!(plain, painted, "borders stay still");
                    }
                }
            }
            assert_eq!(differed, animation != StreamAnimation::Off);
            assert_eq!(plain.draw(), animated.draw(), "{animation:?} at {width}");
            assert!(!animated.timeline.has_streaming_animation());
        }
    }
}

#[test]
fn frames_that_only_advance_the_animation_reuse_the_layout() {
    let mut screen = Screen::new(StreamAnimation::Ember, Rect::new(0, 0, 80, 20));
    let start = Instant::now();
    screen
        .timeline
        .push_assistant_delta_streaming_at("Uploads resume now.", None, start);
    let mut now = start + Duration::from_secs(1);
    assert!(screen.timeline.tick_streaming_animation(now, 80));
    let first = screen.draw();
    screen.timeline.forget_rebuilds();

    now += Duration::from_millis(300);
    assert!(!screen.timeline.tick_streaming_animation(now, 80));
    assert!(screen.timeline.has_streaming_animation());
    assert_ne!(screen.draw(), first);
    assert!(!screen.timeline.rebuilt());

    now += Duration::from_secs(3);
    screen.timeline.tick_streaming_animation(now, 80);
    assert!(!screen.timeline.has_streaming_animation(), "idle again");
}

#[test]
fn scrolling_up_keeps_each_character_at_its_own_age() {
    let area = Rect::new(0, 0, 30, 30);
    let mut screen = Screen::new(StreamAnimation::Decrypt, area);
    let start = Instant::now();
    let text = (0..12).map(|n| format!("row {n}\n\n")).collect::<String>();
    screen
        .timeline
        .push_assistant_delta_streaming_at(&text, None, start);
    for frame in 1..60 {
        let now = start + STREAM_ANIMATION_FRAME_TIME * frame;
        screen.timeline.tick_streaming_animation(now, 30);
        screen.draw();
    }
    let whole = screen.draw();
    // The same rows, with the end of the message below the view.
    let track = &screen.timeline.stream_effects_for_test().tracks[0];
    assert!(!track.births.is_empty());
    let cut = Rect::new(0, 0, 30, 14);
    let mut buffer = Buffer::empty(cut);
    screen.area = cut;
    screen.timeline.scroll_to_top_for_test();
    let clipped = screen.draw();
    for position in cut.positions() {
        buffer[position] = whole[position].clone();
    }
    assert_eq!(clipped, buffer);
}

#[test]
fn a_burst_lands_as_a_sweep_and_old_text_is_not_animated_again() {
    let mut effects = StreamEffects::default();
    let start = Instant::now();
    effects.tick(start, StreamAnimation::Ember);
    // A resumed message: 100 characters were already there and 60 are new.
    effects.sync(3, 60, &[Line::raw("x".repeat(160))]);
    let births = &effects.tracks[0].births;
    assert_eq!(births.len(), 60);
    assert!(births.back().unwrap() - births.front().unwrap() > 0.04);
    assert!(births.iter().is_sorted());

    // Closing bold text removes its markers, and a reflow must not count as new text.
    effects.sync(3, 2, &[Line::raw("x".repeat(156))]);
    assert_eq!(effects.tracks[0].births.len(), 56);
    effects.sync(3, 2, &[Line::raw("x".repeat(190))]);
    assert_eq!(effects.tracks[0].births.len(), 58);

    effects.items_prepended(4);
    effects.item_removed(0);
    assert_eq!(effects.tracks[0].item, 6);
    effects.tick(start + Duration::from_secs(5), StreamAnimation::Ember);
    assert!(!effects.is_active());
}

#[test]
fn the_settings_preview_loops_inside_its_area() {
    let theme = Theme::for_dark_background(true);
    let area = Rect::new(3, 2, 40, 3);
    for animation in StreamAnimation::ALL {
        for tenth in 0..120 {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 50, 8));
            paint_preview(&mut buffer, area, animation, theme, tenth as f32 / 10.0);
            for position in buffer.area.positions() {
                assert!(area.contains(position) || buffer[position].symbol() == " ");
            }
        }
    }
}
