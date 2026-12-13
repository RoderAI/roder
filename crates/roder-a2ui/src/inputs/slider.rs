use super::*;
use gpui::accesskit::{Action, ActionData, Orientation};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Scale {
    min: f64,
    max: f64,
    step: f64,
    current: f64,
}

impl Scale {
    fn new(p: &Value) -> Self {
        let min = p["min"].as_f64().unwrap_or(0.);
        let max = p["max"].as_f64().unwrap_or(100.);
        let (min, max) = if min < max && (max - min).is_finite() {
            (min, max)
        } else {
            (0., 100.)
        };
        let intervals = p["steps"].as_u64().unwrap_or(100).clamp(1, 1_000_000) as f64;
        let step = p["step"]
            .as_f64()
            .filter(|x| *x > 0. && ((max - min) / x).is_finite())
            .unwrap_or((max - min) / intervals)
            .max(f64::MIN_POSITIVE);
        Self {
            min,
            max,
            step,
            current: p["value"].as_f64().unwrap_or(min).clamp(min, max),
        }
    }
    fn ratio(self) -> f32 {
        ((self.current - self.min) / (self.max - self.min)) as f32
    }
    fn at(self, t: f64) -> f64 {
        if t >= 1. {
            return self.max;
        }
        if t <= 0. {
            return self.min;
        }
        let value = self.min + ((self.max - self.min) * t / self.step).round() * self.step;
        let scaled = value * 1e10;
        if scaled.is_finite() {
            (scaled.round() / 1e10).clamp(self.min, self.max)
        } else {
            value.clamp(self.min, self.max)
        }
    }
    fn by(self, steps: f64) -> f64 {
        self.at((self.current - self.min + self.step * steps) / (self.max - self.min))
    }
    fn point_value(self, x: Pixels, bounds: Bounds<Pixels>) -> f64 {
        let offset = f64::from(f32::from(x - bounds.left() - px(7.)));
        let width = f64::from(f32::from(bounds.size.width - px(14.))).max(1.);
        self.at(offset / width)
    }
}

struct Track {
    focus: FocusHandle,
    bounds: Cell<Bounds<Pixels>>,
    dragging: Cell<bool>,
}

impl Input<'_> {
    pub(super) fn slider(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let scale = Scale::new(self.props);
        let theme = self.theme;
        let caption = format!(
            "{}{}",
            scale.current,
            self.props["unit"].as_str().unwrap_or_default()
        );
        let track = window.use_keyed_state(self.id.clone(), cx, |_, cx| Track {
            focus: cx.focus_handle().tab_stop(true),
            bounds: Cell::default(),
            dragging: Cell::default(),
        });
        let disabled = self.disabled();
        if disabled {
            track.read(cx).dragging.set(false);
        }
        let adjust = |step| {
            let change = self.change.clone();
            move |_: Option<&ActionData>, w: &mut Window, cx: &mut App| {
                change("value", scale.by(step).into(), w, cx)
            }
        };
        let pressed = track.clone();
        let moved = track.clone();
        let measured = track.clone();
        let released = track.clone();
        let press = self.change.clone();
        let drag = self.change.clone();
        let key = self.change.clone();
        let slider = div()
            .id("slider")
            .role(Role::Slider)
            .aria_orientation(Orientation::Horizontal)
            .aria_label(self.accessible())
            .aria_value(caption.clone())
            .aria_numeric_value(scale.current)
            .aria_min_numeric_value(scale.min)
            .aria_max_numeric_value(scale.max)
            .aria_numeric_value_step(scale.step)
            .h(px(24.))
            .min_w(px(48.))
            .rounded(px(8.))
            .border_1()
            .border_color(transparent_black())
            .child(
                canvas(
                    move |bounds, _, cx| measured.read(cx).bounds.set(bounds),
                    move |bounds, (), w, _| {
                        // Keep dragging when the cursor leaves the narrow track.
                        if !disabled {
                            w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                                let state = moved.read(cx);
                                if phase != gpui::DispatchPhase::Capture || !state.dragging.get() {
                                    return;
                                }
                                if !event.dragging() {
                                    state.dragging.set(false);
                                    return;
                                }
                                let value = scale.point_value(event.position.x, bounds);
                                if value != scale.current {
                                    drag("value", value.into(), w, cx)
                                }
                                cx.stop_propagation();
                            });
                        }
                        let width = (bounds.size.width - px(14.)).max(px(0.));
                        let start = point(bounds.left() + px(7.), bounds.center().y - px(2.));
                        let fill_width = width * scale.ratio();
                        for (amount, color) in [(width, theme.border), (fill_width, theme.accent)] {
                            w.paint_quad(
                                fill(Bounds::new(start, size(amount, px(4.))), color)
                                    .corner_radii(px(2.)),
                            );
                        }
                        let origin = start + point(fill_width - px(7.), -px(5.));
                        w.paint_quad(
                            fill(Bounds::new(origin, size(px(14.), px(14.))), theme.accent)
                                .corner_radii(px(7.)),
                        );
                    },
                )
                .size_full(),
            )
            .when(!disabled, |d| {
                d.track_focus(&track.read(cx).focus)
                    .cursor_pointer()
                    .focus_visible(move |s| s.border_color(theme.accent))
                    .on_a11y_action(Action::Increment, adjust(1.))
                    .on_a11y_action(Action::Decrement, adjust(-1.))
                    .on_key_down(move |event, w, cx| {
                        let value = match event.keystroke.key.as_str() {
                            "left" | "down" => scale.by(-1.),
                            "right" | "up" => scale.by(1.),
                            "home" => scale.min,
                            "end" => scale.max,
                            _ => return tab(event, w, cx),
                        };
                        key("value", value.into(), w, cx);
                        cx.stop_propagation();
                        w.prevent_default();
                    })
                    .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                        let state = pressed.read(cx);
                        state.dragging.set(true);
                        let value = scale.point_value(event.position.x, state.bounds.get());
                        w.focus(&state.focus.clone(), cx);
                        press("value", value.into(), w, cx);
                        cx.stop_propagation();
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        released.read(cx).dragging.set(false)
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                        track.read(cx).dragging.set(false)
                    })
            });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().min_w_0().truncate().child(self.label()))
                    .child(div().text_color(theme.muted).child(caption)),
            )
            .child(slider)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn snaps_to_fractional_steps_and_handles_degenerate_inputs() {
        let scale = Scale::new(&json!({"min":-1,"max":1,"value":0.2,"step":0.1}));
        assert_eq!(scale.by(1.), 0.3);
        assert_eq!(scale.at(-0.2), -1.);
        assert_eq!(scale.at(1.2), 1.);
        let bad = Scale::new(&json!({"min":1,"max":1,"step":0,"steps":0}));
        assert!(bad.ratio().is_finite() && bad.by(1.).is_finite());
    }
}
