mod track;

use super::*;
use crate::theme::ChromeColors;
use crate::typography;
use std::cell::Cell;
use std::rc::Rc;
use track::THUMB;
pub(super) use track::UltraTrack;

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

fn picker_effort_name(raw: &str) -> String {
    if raw == "persistent" {
        "Persistent · up to 24h".into()
    } else {
        effort_name(raw)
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
    let distance = x - bounds.left() - px(THUMB / 2.);
    let width = (bounds.size.width - px(THUMB)).max(px(1.));
    ((distance / width).clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
}

impl Workspace {
    pub(crate) fn model_trigger(
        &self,
        f: &NativeViewState,
        viewport: &crate::conversation::Viewport<'_>,
        show_label: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let colors = ChromeColors::new(Some(f));
        let open = viewport.active
            && f.composer_picker()
                .is_some_and(|p| matches!(p, "models" | "effort"));
        let effort = self
            .tabs
            .iter()
            .find(|t| t.id == viewport.tab)
            .and_then(|tab| f.reasoning_options.get(selected_index(f, &tab.effort)))
            .unwrap_or(&f.reasoning);
        let highlight = colors.selected.blend(colors.selected_ink.opacity(0.09));
        let surface = if open { highlight } else { colors.selected };
        div()
            .id("model")
            .group("model")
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
            .text_size(px(typography::UI))
            .line_height(px(20.))
            .text_color(colors.selected_ink)
            .cursor_pointer()
            .hover(|d| d.bg(highlight))
            .when(open, |d| d.bg(highlight))
            .when(!show_label, |d| {
                let tip = format!("{} · {}", f.model_label, effort_name(effort));
                d.flex_none()
                    .size(px(30.))
                    .justify_center()
                    .tooltip(move |_, cx| cx.new(|_| crate::icons::Tip(tip.clone(), colors)).into())
                    .child(crate::icons::Icon::Model.draw(colors.selected_ink))
            })
            .when(show_label, |d| {
                d.child(div().truncate().min_w_0().child(f.model_label.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_color(colors.composer_effort_color(effort, surface))
                            .group_hover("model", |d| {
                                d.text_color(colors.composer_effort_color(effort, highlight))
                            })
                            .child(effort_name(effort)),
                    )
            })
            .when(viewport.active, |d| {
                d.child(Self::picker_anchor(self.model_anchor.clone(), open))
            })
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
        let current = &f.reasoning_options[index];
        let ultra = (current == "ultra").then(|| self.ultra_track.clone());
        div()
            .id("reasoning-slider")
            .role(Role::Slider)
            .aria_label("Reasoning effort")
            .aria_value(effort_name(current))
            .w_full()
            .h(px(30.))
            .relative()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(track::track(index, count, colors.ink, ultra))
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left_0()
                    .right(px(THUMB))
                    .child(
                        div()
                            .absolute()
                            .left(relative(ratio))
                            .size(px(THUMB))
                            .rounded_full()
                            .bg(white())
                            .shadow_sm()
                            .when(focused, |d| {
                                d.border_2().border_color(colors.effort_color(current))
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
        let accent = colors.effort_color(current);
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
                    .child(
                        crate::icons::Icon::Bolt
                            .draw(colors.muted)
                            .absolute()
                            .left_0(),
                    )
                    .child(
                        crate::conversation::label("effort-name", picker_effort_name(current))
                            .text_size(px(typography::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(accent),
                    ),
            )
            .child(
                control("change-model", format!("{}  ›", f.model_label))
                    .aria_label("Change model")
                    .aria_keyshortcuts("Control+M")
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
                        .text_size(px(typography::SMALL))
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
    fn persistent_budget_is_visible_before_selection() {
        assert_eq!(
            super::picker_effort_name("persistent"),
            "Persistent · up to 24h"
        );
        assert_eq!(super::effort_name("persistent"), "Persistent");
        assert_eq!(super::picker_effort_name("ultra"), "Ultra");
    }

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
