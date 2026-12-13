use super::*;
use crate::theme::ChromeColors;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct EffortState {
    preview: Option<usize>,
    dragging: bool,
    model_focus: bool,
}

fn effort_name(raw: &str) -> String {
    match raw {
        "none" | "off" => "Off".into(),
        "xhigh" => "Extra high".into(),
        "" => "Auto".into(),
        other => {
            let mut chars = other.chars();
            chars.next().unwrap().to_uppercase().chain(chars).collect()
        }
    }
}

fn selected_index(f: &NativeViewState, state: &EffortState) -> usize {
    state
        .preview
        .or_else(|| f.palette.as_ref().map(|p| p.selected))
        .unwrap_or(0)
        .min(f.reasoning_options.len().saturating_sub(1))
}

fn stop_at(bounds: Bounds<Pixels>, x: Pixels, count: usize) -> usize {
    let distance = x - bounds.left() - px(14.);
    let width = (bounds.size.width - px(28.)).max(px(1.));
    ((distance / width).clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
}

fn bolt(color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x, y| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.1));
            path.move_to(at(8., 1.));
            for (x, y) in [(1., 9.), (6., 9.), (5., 14.), (12., 6.), (7., 6.)] {
                path.line_to(at(x, y));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .left_0()
    .size(px(15.))
}

impl Workspace {
    pub(crate) fn model_trigger(&self, f: &NativeViewState, cx: &Context<Self>) -> Stateful<Div> {
        let colors = ChromeColors::new(Some(f));
        let accent = crate::theme::effort_color(f);
        let open = f
            .composer_picker()
            .is_some_and(|p| matches!(p, "models" | "effort"));
        let anchor = self.model_anchor.clone();
        let effort = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|tab| f.reasoning_options.get(selected_index(f, &tab.effort)))
            .unwrap_or(&f.reasoning);
        div()
            .id("model")
            .role(Role::Button)
            .aria_label(f.model.clone())
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .rounded_full()
            .px_2()
            .py_1()
            .text_size(px(13.))
            .text_color(colors.selected_ink)
            .cursor_pointer()
            .hover(|d| d.bg(colors.selected_ink.opacity(0.09)))
            .when(open, |d| d.bg(colors.selected_ink.opacity(0.09)))
            .child(div().truncate().min_w_0().child(f.model_label.clone()))
            .child(
                div()
                    .flex_none()
                    .text_color(accent)
                    .child(effort_name(effort)),
            )
            .child(
                canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Effort)))
    }

    pub(super) fn effort_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) else {
            return false;
        };
        let Some(f) = tab
            .frame
            .as_deref()
            .filter(|f| f.composer_picker() == Some("effort"))
        else {
            return false;
        };
        let state = &mut tab.effort;
        let index = selected_index(f, state);
        let last = f.reasoning_options.len().saturating_sub(1);
        match key {
            "escape" => self.send(NativeInput::ClosePicker),
            "tab" => {
                state.model_focus = !state.model_focus || f.reasoning_options.len() < 2;
                state.preview = Some(index);
            }
            "enter" | "space" if state.model_focus || f.reasoning_options.len() < 2 => {
                self.send(NativeInput::Models)
            }
            "enter" | "space" => self.apply_effort(index),
            "left" | "right" | "up" | "down" | "home" | "end" => {
                state.model_focus = false;
                state.preview = Some(match key {
                    "home" => 0,
                    "end" => last,
                    "left" | "down" => index.saturating_sub(1),
                    _ => (index + 1).min(last),
                });
            }
            _ => {}
        }
        cx.notify();
        true
    }

    fn apply_effort(&self, index: usize) {
        if let Some(id) = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.frame.as_ref())
            .filter(|f| f.composer_picker() == Some("effort"))
            .and_then(|f| f.reasoning_options.get(index))
        {
            self.send(NativeInput::Select {
                source: "effort".into(),
                id: id.clone(),
            });
        }
    }

    fn slider(
        &self,
        f: &NativeViewState,
        index: usize,
        focused: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let count = f.reasoning_options.len();
        let ratio = index as f32 / (count - 1) as f32;
        let colors = ChromeColors::new(Some(f));
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measured = bounds.clone();
        let down = bounds.clone();
        let motion = bounds.clone();
        let release = move |app: &mut Workspace,
                            e: &MouseUpEvent,
                            _: &mut Window,
                            _: &mut Context<Workspace>| {
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == app.active)
                && std::mem::take(&mut tab.effort.dragging)
            {
                app.apply_effort(stop_at(bounds.get(), e.position.x, count));
            }
        };
        let mut fill = div()
            .absolute()
            .inset_0()
            .rounded_full()
            .overflow_hidden()
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0x305cee), 0.),
                linear_color_stop(rgb(0xa354ff), 1.),
            ));
        for (x, y, r) in [
            (0.07, 0.69, 1.5),
            (0.08, 0.32, 2.),
            (0.12, 0.45, 2.5),
            (0.17, 0.46, 1.5),
            (0.29, 0.37, 2.),
            (0.41, 0.36, 2.),
            (0.49, 0.48, 2.),
            (0.5, 0.59, 1.),
            (0.51, 0.43, 1.5),
            (0.58, 0.43, 2.),
            (0.6, 0.69, 1.5),
            (0.73, 0.64, 3.),
            (0.89, 0.55, 2.),
        ] {
            fill = fill.child(
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .size(px(r))
                    .rounded_full()
                    .bg(white().opacity(0.58)),
            );
        }
        div()
            .id("reasoning-slider")
            .role(Role::Slider)
            .aria_label("Reasoning effort")
            .aria_value(effort_name(&f.reasoning_options[index]))
            .w_full()
            .h(px(30.))
            .relative()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .bottom(px(3.))
                    .left_0()
                    .right_0()
                    .rounded_full()
                    .bg(colors.ink.opacity(0.12))
                    .child(
                        div().absolute().inset_0().mr(px(28.)).child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(relative(ratio))
                                .child(fill.right(-px(15.))),
                        ),
                    ),
            )
            .child(
                div().absolute().top(px(1.)).left_0().right(px(28.)).child(
                    div()
                        .absolute()
                        .left(relative(ratio))
                        .size(px(28.))
                        .rounded_full()
                        .bg(white())
                        .shadow_sm()
                        .when(focused, |d| {
                            d.border_2().border_color(crate::theme::effort_color(f))
                        }),
                ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == app.active) {
                        tab.effort.dragging = true;
                        tab.effort.model_focus = false;
                        tab.effort.preview = Some(stop_at(down.get(), e.position.x, count));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == app.active)
                    && tab.effort.dragging
                {
                    tab.effort.preview = Some(stop_at(motion.get(), e.position.x, count));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release.clone()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
    }

    pub(super) fn effort_view(&self, tab: &Tab, f: &NativeViewState, cx: &Context<Self>) -> Div {
        let colors = ChromeColors::new(Some(f));
        let index = selected_index(f, &tab.effort);
        let current = f.reasoning_options.get(index).unwrap_or(&f.reasoning);
        let accent = crate::theme::effort_color(f);
        div()
            .flex()
            .flex_col()
            .items_center()
            .px_3()
            .py_2()
            .line_height(px(20.))
            .child(
                div()
                    .relative()
                    .flex()
                    .w_full()
                    .justify_center()
                    .items_center()
                    .child(bolt(colors.muted))
                    .child(
                        crate::conversation::label("effort-name", effort_name(current))
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(accent),
                    ),
            )
            .child(
                control("change-model", format!("{}  ›", f.model_label))
                    .aria_label("Change model")
                    .py_0()
                    .max_w_full()
                    .truncate()
                    .text_color(colors.muted)
                    .border_1()
                    .border_color(if tab.effort.model_focus {
                        colors.muted.into()
                    } else {
                        transparent_black()
                    })
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Models))),
            )
            .when(f.reasoning_options.len() > 1, |d| {
                d.child(div().w_full().mt_2().child(self.slider(
                    f,
                    index,
                    tab.effort.preview.is_some() && !tab.effort.model_focus && !tab.effort.dragging,
                    cx,
                )))
            })
            .when(f.reasoning_options.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(colors.muted)
                        .child(f.palette.as_ref().unwrap().empty_message),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::stop_at;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn effort_stops_snap_and_clamp_even_on_release_outside_the_track() {
        let track = Bounds::new(point(px(10.), px(100.)), size(px(228.), px(30.)));
        for (x, stop) in [
            (0., 0),
            (24., 0),
            (48., 0),
            (50., 1),
            (124., 2),
            (224., 4),
            (310., 4),
        ] {
            assert_eq!(stop_at(track, px(x), 5), stop);
        }
    }
}
