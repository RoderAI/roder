use gpui::{prelude::*, *};
use std::f32::consts::{PI, TAU};
use std::time::Duration;

pub(super) const THUMB: f32 = 28.;
const PRIMARY: u32 = 0x0085ff;

pub(super) fn track(
    index: usize,
    count: usize,
    ink: Rgba,
    ultra: Option<Entity<UltraTrack>>,
) -> Div {
    let ratio = index as f32 / (count - 1) as f32;
    let mut rail = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(3.))
        .bottom(px(3.))
        .rounded_full()
        .bg(ink.opacity(0.11));
    // The thumb travels between the centres of the two end caps.
    let animated = ultra.is_some();
    if index > 0 {
        let fill = div().absolute().inset_0().right(-px(THUMB / 2.));
        let fill = match ultra {
            Some(animation) => fill.child(animation),
            None => fill.rounded_l_full().bg(rgb(PRIMARY)),
        };
        rail = rail.child(
            div().absolute().inset_0().mr(px(THUMB)).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(ratio))
                    .child(fill),
            ),
        );
    }
    if animated {
        return rail;
    }
    let mut stops = div().absolute().inset_0().mr(px(THUMB));
    for i in 0..count {
        if i != index {
            let color = if i < index {
                white().opacity(0.4)
            } else {
                ink.opacity(0.26).into()
            };
            stops = stops.child(
                div()
                    .absolute()
                    .left(relative(i as f32 / (count - 1) as f32))
                    .ml(px(THUMB / 2. - 2.))
                    .top(px(10.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(color),
            );
        }
    }
    rail.child(stops)
}

// Mount only for the visible Ultra picker. GPUI freezes repeating animations at
// their first frame when reduced motion is enabled and drops the timer on unmount.
pub(in crate::workspace) struct UltraTrack;

impl Render for UltraTrack {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cycle = Animation::new(Duration::from_secs(8))
            .repeat()
            .with_max_fps(30.);
        div()
            .size_full()
            .with_animation("ultra", cycle, |d, phase| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| paint(bounds, phase, window),
                    )
                    .size_full(),
                )
            })
    }
}

struct Particle {
    x: f32,
    y: f32,
    radius: f32,
    opacity: f32,
}

fn particle(i: usize, phase: f32) -> Particle {
    // Stagger births and vary flight times while keeping the loop seamless.
    let seed = i as f32;
    let age = (phase * (2 + i % 3) as f32 + seed * 0.618034).fract();
    let drift = seed * 2.4 + age * TAU;
    let glow = (age * PI).sin();
    Particle {
        x: 1. - age,
        y: 0.5 + 0.21 * (seed * 1.73).sin() + 0.13 * drift.sin(),
        radius: 0.65 + 0.7 * (seed * 1.31).sin().abs() * glow,
        opacity: glow.sqrt() * (0.64 + 0.28 * (drift * 2.).cos()),
    }
}

fn paint(bounds: Bounds<Pixels>, phase: f32, window: &mut Window) {
    let wave = phase * TAU;
    let blue = rgb(0x1859f8).blend(rgb(0x5538fd).opacity(0.5 + 0.45 * wave.sin()));
    let violet = rgb(0x704aff).blend(rgb(0xb23dff).opacity(0.5 + 0.45 * wave.cos()));
    let light = rgb(0x638aff).blend(rgb(0xd584ff).opacity(0.55 + 0.4 * (wave * 2.).sin()));
    let crest = (bounds.size.width * (0.48 + 0.27 * wave.sin())).round();
    let height = bounds.size.height;
    let left = Bounds::new(bounds.origin, size(crest, height));
    let right = Bounds::new(left.top_right(), size(bounds.size.width - crest, height));
    let gradient = |a, b| linear_gradient(90., linear_color_stop(a, 0.), linear_color_stop(b, 1.));
    window.paint_quad(fill(left, gradient(blue, light)).corner_radii(Corners {
        top_left: height / 2.,
        bottom_left: height / 2.,
        ..Default::default()
    }));
    window.paint_quad(fill(right, gradient(light, violet)));
    // Emit from under the thumb. Keep halos inside the rail's rounded edge.
    let travel = bounds.size.width - height;
    if travel <= px(0.) {
        return;
    }
    for i in 0..24 {
        let spark = particle(i, phase);
        let center = bounds.origin + point(height / 2. + travel * spark.x, height * spark.y);
        for (scale, opacity) in [(2.5, 0.13), (1., 1.)] {
            let r = px(spark.radius * scale);
            let dot = Bounds::new(center - point(r, r), size(r * 2., r * 2.));
            window.paint_quad(fill(dot, white().opacity(spark.opacity * opacity)).corner_radii(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::particle;

    #[test]
    fn sparks_travel_fade_and_loop_inside_the_rail() {
        for i in 0..24 {
            let start = particle(i, 0.);
            let end = particle(i, 1.);
            assert!((start.x - end.x).abs() < 0.00001);
            assert!((start.opacity - end.opacity).abs() < 0.0001);
            for frame in 0..240 {
                let spark = particle(i, frame as f32 / 240.);
                assert!((0.0..=1.).contains(&spark.x));
                assert!((0.0..=1.).contains(&spark.opacity));
                assert!(spark.y.min(1. - spark.y) * 24. >= spark.radius * 2.5);
            }
        }
        assert_eq!(particle(0, 0.).opacity, 0.);
        assert!(particle(0, 0.1).x > particle(0, 0.2).x);
    }
}
