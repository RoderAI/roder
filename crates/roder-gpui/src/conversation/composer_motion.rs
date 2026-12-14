use super::*;
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Clone, Copy)]
struct Slide {
    start: Instant,
    from: f32,
    target: f32,
}

impl Slide {
    fn sample(&mut self, now: Instant, target: f32, immediate: bool) -> f32 {
        let t = (now.duration_since(self.start).as_secs_f32() / 0.16).min(1.);
        let value = self.from + (self.target - self.from) * t * t * (3. - 2. * t);
        if immediate || self.target != target {
            *self = Self {
                start: now,
                from: if immediate { target } else { value },
                target,
            };
            return self.from;
        }
        if t == 1. { target } else { value }
    }
}

pub(super) struct Reveal {
    pub amount: f32,
    height: Rc<Cell<Pixels>>,
}

impl Reveal {
    pub fn for_pane(pane: &Viewport<'_>, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let now = Instant::now();
        let target = if pane.active { 1. } else { 0. };
        let state = window.use_keyed_state(("composer-slide", pane.tab), cx, |_, _| {
            (
                Cell::new(Slide {
                    start: now,
                    from: 0.,
                    target,
                }),
                Rc::new(Cell::new(px(0.))),
            )
        });
        let (slide, height) = state.read(cx);
        let mut motion = slide.get();
        let amount = motion.sample(now, target, !pane.split || cx.reduce_motion());
        slide.set(motion);
        if amount != target {
            window.request_animation_frame();
        }
        Self {
            amount,
            height: height.clone(),
        }
    }

    pub fn wrap(self, composer: Div, active: bool) -> Div {
        // Measure the unconstrained draft and tray. Only their slot in the
        // footer changes size, so text stays wrapped and the transcript follows.
        let height = self.height;
        let amount = self.amount;
        div()
            .relative()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .when(amount < 1., |d| {
                d.h(height.get() * amount).overflow_hidden().opacity(amount)
            })
            .on_children_prepainted(move |children, _, _| {
                if let Some(child) = children.first() {
                    height.set(child.size.height);
                }
            })
            .child(composer.flex_none())
            .when(!active, |d| d.child(div().absolute().inset_0().occlude()))
    }
}

#[cfg(test)]
mod tests {
    use super::Slide;
    use std::time::{Duration, Instant};

    #[test]
    fn reversing_focus_preserves_height_and_reduced_motion_snaps() {
        let start = Instant::now();
        let mut slide = Slide {
            start,
            from: 0.,
            target: 1.,
        };
        let mid = start + Duration::from_millis(80);
        assert_eq!(slide.sample(mid, 1., false), 0.5);
        assert_eq!(slide.sample(mid, 0., false), 0.5);
        assert_eq!(
            slide.sample(mid + Duration::from_millis(80), 0., false),
            0.25
        );
        assert_eq!(
            slide.sample(mid + Duration::from_millis(160), 0., false),
            0.
        );
        assert_eq!(slide.sample(mid + Duration::from_millis(170), 1., true), 1.);
    }
}
