use gpui::{prelude::*, *};
use std::{f32::consts::TAU, time::Duration};

#[derive(IntoElement)]
pub(super) struct Activity(pub Rgba);

impl RenderOnce for Activity {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Keep animation invalidations local to the visible indicator.
        let key = ("working", u32::from(self.0) as usize);
        window.use_keyed_state(key, cx, |_, _| Spinner(self.0))
    }
}

struct Spinner(Rgba);

impl Render for Spinner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = self.0;
        let indicator = div()
            .id("activity")
            .role(Role::Status)
            .aria_label("Working")
            .flex_none()
            .size(px(14.));
        if cx.reduce_motion() {
            return indicator.child(ring(ink, 0.)).into_any_element();
        }
        indicator
            .with_animation(
                "spin",
                Animation::new(Duration::from_millis(800))
                    .repeat_synced()
                    .with_steps(8),
                move |d, phase| d.child(ring(ink, phase)),
            )
            .into_any_element()
    }
}

fn ring(ink: Rgba, phase: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for i in 0..8 {
                let (y, x) = (TAU * (phase + i as f32 / 8.)).sin_cos();
                let origin = bounds.center() + point(px(5. * x - 1.2), px(5. * y - 1.2));
                let dot = Bounds::new(origin, size(px(2.4), px(2.4)));
                window.paint_quad(
                    fill(dot, ink.opacity(0.23 + i as f32 * 0.11)).corner_radii(px(1.2)),
                );
            }
        },
    )
    .size_full()
}
