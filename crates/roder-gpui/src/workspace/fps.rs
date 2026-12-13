//! Sample ordinary workspace redraws. Scheduling animation frames here would
//! turn an idle window into a benchmark of the counter itself.
use crate::{icons::Tip, markdown::MONO, theme::ChromeColors};
use gpui::{
    App, Context, IntoElement, Render, Role, SharedString, Task, Window, div, prelude::*, px,
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const SAMPLE: Duration = Duration::from_millis(500);
const UPDATE: Duration = Duration::from_millis(200);
const IDLE: Duration = Duration::from_secs(1);

pub(super) fn badge(
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    // The state belongs to this window and drops with the badge when hidden.
    let counter = window.use_state(cx, |_, _| Counter::default());
    div()
        .id("fps-counter")
        .flex_none()
        .w(px(72.))
        .py(px(3.))
        .rounded_md()
        .bg(colors.selected.opacity(0.65))
        .text_color(colors.ink)
        .font_family(MONO)
        .text_size(px(11.))
        .line_height(px(14.))
        .tooltip(move |_, cx| {
            cx.new(|_| {
                Tip(
                    "Workspace redraws per second and longest frame gap in the last 500 ms".into(),
                    colors,
                )
            })
            .into()
        })
        .child(counter)
}

#[derive(Default)]
struct Counter {
    frames: VecDeque<Instant>,
    reading: Option<Reading>,
    idle_timer: Option<Task<()>>,
    idle_redraw: bool,
}

struct Reading {
    at: Instant,
    rate: SharedString,
    peak: SharedString,
    label: SharedString,
}

impl Counter {
    fn record(&mut self, now: Instant, cx: &Context<Self>) {
        // Exclude the single redraw used to clear a stale reading.
        if std::mem::take(&mut self.idle_redraw) {
            return;
        }
        if self.frames.back().is_some_and(|last| now - *last >= IDLE) {
            self.frames.clear();
        }
        self.frames.push_back(now);
        // Retain the interval crossing the window boundary, including slow frames.
        while self.frames.len() > 2 && now - self.frames[1] >= SAMPLE {
            self.frames.pop_front();
        }
        let elapsed = now - self.frames[0];
        if elapsed.is_zero()
            || self.reading.as_ref().is_some_and(|r| now - r.at < UPDATE)
            || (self.frames.len() < 4 && elapsed < UPDATE)
        {
            return;
        }

        let fps = (self.frames.len() - 1) as f64 / elapsed.as_secs_f64();
        let peak = self
            .frames
            .iter()
            .zip(self.frames.iter().skip(1))
            .map(|(a, b)| *b - *a)
            .max()
            .unwrap_or_default();
        let peak_ms = peak.as_secs_f64() * 1_000.;
        self.reading = Some(Reading {
            at: now,
            rate: format!("{fps:.0} FPS").into(),
            peak: format!("max {peak_ms:.1}ms").into(),
            label: format!("{fps:.0} FPS, longest frame gap {peak_ms:.1} milliseconds").into(),
        });
        // Replacing the task cancels the previous timeout. No polling while idle.
        self.idle_timer = Some(cx.spawn(async |this, cx| {
            cx.background_executor().timer(IDLE).await;
            let _ = this.update(cx, |counter, cx| {
                counter.frames.clear();
                counter.reading = None;
                counter.idle_redraw = true;
                cx.notify();
            });
        }));
    }
}

impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.record(Instant::now(), cx);
        let (rate, peak, label) = match &self.reading {
            Some(r) => (r.rate.clone(), r.peak.clone(), r.label.clone()),
            None => ("— FPS".into(), "Idle".into(), "FPS counter idle".into()),
        };
        div()
            .id("fps-reading")
            .role(Role::Label)
            .aria_label(label)
            .flex()
            .flex_col()
            .items_center()
            .child(rate)
            .child(div().text_size(px(10.)).opacity(0.8).child(peak))
    }
}
