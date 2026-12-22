//! What streamed text costs per frame: time to update, lay out and paint the transcript, and
//! bytes sent to the terminal. Run it with `make bench-stream-animation`.

use std::{
    cell::Cell,
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};

use ratatui::{
    Terminal, TerminalOptions, Viewport,
    backend::CrosstermBackend,
    layout::Rect,
    widgets::{Paragraph, Wrap},
};

use super::super::{Theme, scroll_accel::ScrollSettings, tool_timeline::TimelineState};
use super::{STREAM_ANIMATION_FRAME_TIME, StreamAnimation};

const PARAGRAPH: &str = "The **retry loop** never resets its timer, so every failure waits longer \
    than the last one, even after a successful request in between. The fix is one line in \
    `client.rs`: call `backoff.reset()` as soon as a response arrives.\n\n\
    - **Before:** a brief outage could stall uploads for ten minutes\n\
    - **After:** uploads resume about two seconds after the server returns\n\n";
const CODE: &str = "```rust\nfn next_delay(&mut self) -> Duration {\n    let delay = self.base * \
    2u32.pow(self.attempts.min(8));\n    self.attempts += 1;\n    delay.min(self.max_delay)\n}\n```\n\n";

#[derive(Clone, Default)]
struct ByteCount(Rc<Cell<usize>>);

impl Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.set(self.0.get() + bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Frames(Vec<(Duration, usize)>);

impl Frames {
    fn report(mut self) -> String {
        if self.0.is_empty() {
            return format!("{:>32}", "-");
        }
        let kilobytes = self.0.iter().map(|frame| frame.1).sum::<usize>() as f64
            / self.0.len() as f64
            / STREAM_ANIMATION_FRAME_TIME.as_secs_f64()
            / 1000.0;
        self.0.sort();
        let at = |part: f64| {
            let index = (self.0.len() - 1) as f64 * part;
            self.0[index as usize].0.as_secs_f64() * 1e6
        };
        format!("{:>8.0} {:>8.0} {kilobytes:>9.0} KB/s", at(0.5), at(0.99))
    }
}

/// Returns frames that revealed text, and frames that only advanced the animation.
fn stream(history: &str, reply: &str, animation: StreamAnimation, area: Rect) -> [Frames; 2] {
    let bytes = ByteCount::default();
    let options = TerminalOptions {
        viewport: Viewport::Fixed(area),
    };
    let backend = CrosstermBackend::new(bytes.clone());
    let mut terminal = Terminal::with_options(backend, options).unwrap();
    let mut theme = Theme::for_dark_background(true);
    theme.true_color = true;
    let settings = super::super::TimelineSettings {
        stream_animation: animation,
        ..Default::default()
    };
    let mut timeline = TimelineState::new(ScrollSettings::default(), settings);
    let mut now = Instant::now();
    timeline.push_user("why do uploads stall?");
    timeline.push_assistant_delta_streaming_at(history, None, now);
    timeline.flush_streaming_animation();

    let mut chars = reply.chars().peekable();
    let mut frames = [Frames::default(), Frames::default()];
    while chars.peek().is_some() || timeline.has_streaming_animation() {
        let chunk = chars.by_ref().take(6).collect::<String>();
        if !chunk.is_empty() {
            timeline.push_assistant_delta_streaming_at(&chunk, None, now);
        }
        now += STREAM_ANIMATION_FRAME_TIME;
        bytes.0.set(0);
        let started = Instant::now();
        let revealed = timeline.tick_streaming_animation(now, area.width);
        terminal
            .draw(|frame| {
                let (render, links) = timeline.render_with_links(theme, area, 0);
                let paragraph = Paragraph::new(render.text)
                    .style(theme.text())
                    .scroll((render.text_scroll, 0))
                    .wrap(Wrap { trim: false });
                frame.render_widget(paragraph, area);
                links.extract(frame.buffer_mut(), area, &mut Default::default());
                timeline.paint_stream_effects(frame.buffer_mut(), area, theme);
            })
            .unwrap();
        frames[usize::from(!revealed)]
            .0
            .push((started.elapsed(), bytes.0.get()));
    }
    frames
}

#[test]
#[ignore = "benchmark; run with make bench-stream-animation"]
fn stream_animation_frame_cost() {
    let reply = [PARAGRAPH, CODE, PARAGRAPH, PARAGRAPH].concat();
    let long = [PARAGRAPH, CODE].concat().repeat(60);
    let columns = "  p50 us   p99 us       output";
    println!("\n{:<26}{:>32}{:>32}", "", "new text", "animation only");
    println!("{:<26}{columns}  {columns}", "");
    for (name, history, area) in [
        ("short reply, 120x50", "", Rect::new(0, 0, 120, 50)),
        (
            "30 KB reply, 120x50",
            long.as_str(),
            Rect::new(0, 0, 120, 50),
        ),
        (
            "30 KB reply, 240x80",
            long.as_str(),
            Rect::new(0, 0, 240, 80),
        ),
    ] {
        println!("{name}");
        for animation in StreamAnimation::ALL {
            let [new_text, effect] = stream(history, &reply, animation, area).map(Frames::report);
            println!("  {:<24}{new_text}{effect}", animation.label());
        }
    }
}
