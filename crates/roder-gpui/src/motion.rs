use gpui::{Animation, AnimationExt, IntoElement, Styled};
use std::time::Duration;

pub(crate) fn enter() -> Animation {
    Animation::new(Duration::from_millis(120)).with_easing(|t| 1. - (1. - t).powi(3))
}

pub(crate) fn fade_in(
    element: impl IntoElement + Styled + 'static,
    id: &'static str,
) -> impl IntoElement {
    element.with_animation(id, enter(), |element, t| element.opacity(0.75 + 0.25 * t))
}
