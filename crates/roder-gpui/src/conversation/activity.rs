//! One line of live turn progress, anchored to the composer.
use crate::typography;
use crate::{icons::Tip, theme::ChromeColors};
use gpui::{prelude::*, *};
use roder_tui::NativeViewState;
use std::time::Duration;

pub(super) fn line(
    frame: &NativeViewState,
    colors: ChromeColors,
    background: Rgba,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let animate = frame.status_running && !cx.reduce_motion();
    let caption = super::label("status", frame.status.clone())
        .relative()
        .min_w_0()
        .max_w_full()
        .truncate()
        .text_size(px(typography::PRIMARY))
        .line_height(px(typography::PRIMARY_LINE))
        .text_color(if animate { colors.ink } else { colors.muted })
        .when(frame.status.len() > 32, |d| {
            let full = frame.status.clone();
            d.tooltip(move |_, cx| cx.new(|_| Tip(full.clone(), colors)).into())
        })
        .when(animate, |d| {
            let key = ("status-sheen", u32::from(background) as usize);
            d.child(window.use_keyed_state(key, cx, |_, _| Sheen(background)))
        });

    // Shrink-wrap the label so the sweep follows the visible text width.
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .child(caption)
}

// This view only exists for a visible, running turn. Its animation and timer
// drop together when the turn stops or the user switches to an idle thread.
struct Sheen(Rgba);

impl Render for Sheen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let background = self.0;
        let cycle = Animation::new(Duration::from_millis(2050))
            .repeat()
            .with_max_fps(30.);
        div()
            .absolute()
            .inset_0()
            .with_animation("sweep", cycle, move |d, phase| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| paint(bounds, phase, background, window),
                    )
                    .size_full(),
                )
            })
    }
}

fn paint(bounds: Bounds<Pixels>, phase: f32, bg: Rgba, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    for &[(x, a), (end, b)] in stops(width, phase).array_windows() {
        if end <= x {
            continue;
        }
        let slice = Bounds::new(
            bounds.origin + point(px(x), px(0.)),
            size(px(end - x), bounds.size.height),
        );
        let fade = linear_gradient(
            90.,
            linear_color_stop(bg.opacity(a), 0.),
            linear_color_stop(bg.opacity(b), 1.),
        );
        window.paint_quad(fill(slice, fade));
    }
}

// Fade ink towards the conversation background, leaving the center clear.
// The same mask works on light and dark themes without a visible rectangle.
fn stops(width: f32, phase: f32) -> [(f32, f32); 7] {
    let radius = (width * 0.36).clamp(22., 76.);
    let center = (width + 2. * radius) * (phase / 0.84).min(1.) - radius;
    let stop = |x: f32| {
        let x = x.clamp(0., width);
        let distance = ((x - center).abs() / radius).min(1.);
        (x, 0.33 * distance * distance * (3. - 2. * distance))
    };
    [
        stop(0.),
        stop(center - radius),
        stop(center - radius * 0.35),
        stop(center),
        stop(center + radius * 0.35),
        stop(center + radius),
        stop(width),
    ]
}

#[cfg(test)]
mod tests {
    use super::stops;

    #[test]
    fn sweep_crosses_visible_text_and_restarts_between_passes() {
        for width in [12., 56., 710.] {
            let start = stops(width, 0.);
            let middle = stops(width, 0.42);
            let end = stops(width, 1.);
            assert!(
                start
                    .iter()
                    .chain(&end)
                    .all(|(_, a)| (*a - 0.33).abs() < 0.001)
            );
            assert_eq!(middle[3], (width / 2., 0.));
            assert!(middle[0].1 > middle[3].1 && middle[6].1 > middle[3].1);
            for phase in [0., 0.1, 0.42, 0.65, 0.84, 1.] {
                let row = stops(width, phase);
                assert_eq!((row[0].0, row[6].0), (0., width));
                assert!(row.windows(2).all(|pair| pair[0].0 <= pair[1].0));
            }
        }
    }
}
