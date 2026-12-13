//! A narrow thumb with a wider hit target. The list owns all scroll offsets.
use crate::theme::{ChromeColors, readable_ink};
use crate::typography;
use crate::workspace::Workspace;
use gpui::{prelude::*, *};

const WIDTH: f32 = 14.;
const INSET: f32 = 3.;

fn restore_height_hints(list: &ListState, previous_width: Pixels) -> bool {
    // GPUI discards even the initial height estimates on first layout and
    // whenever the available row width changes. Re-seed only at that point,
    // preserving the visible rows' measured heights and logical scroll anchor.
    if list.viewport_bounds().size.width == previous_width || list.is_scrolled_to_end().is_some() {
        return false;
    }
    list.clone()
        .with_uniform_item_height(px(super::ESTIMATED_ROW_HEIGHT));
    true
}

#[derive(Clone, Copy)]
struct Track {
    length: Pixels,
    thumb: Pixels,
    max: Pixels,
}

impl Track {
    fn new(height: Pixels, max: Pixels) -> Option<Self> {
        let length = height - px(2. * INSET);
        if max <= px(0.) || length <= px(2.) {
            return None;
        }
        let thumb =
            (length * (height / (height + max))).clamp(px(26.).min(length / 2.), length - px(1.));
        Some(Self { length, thumb, max })
    }

    fn read(list: &ListState) -> Option<Self> {
        Self::new(
            list.viewport_bounds().size.height,
            list.max_offset_for_scrollbar().y,
        )
    }

    fn position(self, list: &ListState) -> f32 {
        if list.is_following_tail() {
            1.
        } else {
            (-list.scroll_px_offset_for_scrollbar().y / self.max).clamp(0., 1.)
        }
    }

    fn top(self, position: f32) -> Pixels {
        px(INSET) + (self.length - self.thumb) * position
    }

    // Grabbing the thumb retains the exact grab point; clicking the track
    // centres the thumb on the pointer and allows a drag in the same gesture.
    fn grab(self, y: Pixels, position: f32) -> f32 {
        let fraction = (y - self.top(position)) / self.thumb;
        if (0. ..=1.).contains(&fraction) {
            fraction
        } else {
            0.5
        }
    }

    fn seek(self, y: Pixels, grab: f32) -> f32 {
        ((y - px(INSET) - self.thumb * grab) / (self.length - self.thumb)).clamp(0., 1.)
    }
}

#[derive(Default)]
struct State {
    hovered: bool,
    drag: Option<Drag>,
}

struct Drag {
    list: ListState,
    grab: f32,
    position: f32,
}

impl Drop for Drag {
    fn drop(&mut self) {
        // Also unfreeze the height when switching tabs mid-gesture.
        self.list.scrollbar_drag_ended();
    }
}

impl Drag {
    fn seek(&mut self, y: Pixels) {
        if let Some(track) = Track::read(&self.list) {
            self.position = track.seek(y - self.list.viewport_bounds().top(), self.grab);
            self.list
                .set_offset_from_scrollbar(point(px(0.), -track.max * self.position));
        }
    }
}

pub(super) fn view(
    thread_id: &str,
    scroll: &ListState,
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let key = SharedString::from(format!("history-scrollbar-{thread_id}"));
    let state = window.use_keyed_state(key, cx, |_, _| State::default());
    let model = state.read(cx);
    let dragging = model.drag.as_ref().map(|drag| drag.position);
    let highlighted = model.hovered || dragging.is_some();
    let previous_width = scroll.viewport_bounds().size.width;
    let track = Track::read(scroll);
    let position = dragging.unwrap_or_else(|| track.map_or(0., |t| t.position(scroll)));
    let percent = (position * 100.).round();
    let list = scroll.clone();
    let start = state.clone();
    let hover = state.clone();
    let end = state.clone();
    let release = move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
        if end.read(cx).drag.is_some() {
            end.update(cx, |s, cx| {
                s.drag = None;
                cx.notify();
            });
            cx.stop_propagation();
        }
    };
    let paint_list = scroll.clone();
    let adjust = |direction: f32| {
        let list = scroll.clone();
        move |_: Option<&gpui::accesskit::ActionData>, window: &mut Window, _: &mut App| {
            if let Some(track) = Track::read(&list) {
                let next = (track.position(&list) + direction * 0.01).clamp(0., 1.);
                list.set_offset_from_scrollbar(point(px(0.), -track.max * next));
                window.refresh();
            }
        }
    };
    div()
        .id("history-scrollbar")
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(WIDTH))
        .when_some(track, |bar, track| {
            bar.role(Role::ScrollBar)
                .aria_label("Conversation position")
                .aria_description("Click to jump or drag to scroll")
                .aria_orientation(Orientation::Vertical)
                .aria_value(format!("{percent:.0}%"))
                .aria_numeric_value(percent as f64)
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_numeric_value_step(1.)
                .on_a11y_action(AccessibleAction::Increment, adjust(1.))
                .on_a11y_action(AccessibleAction::Decrement, adjust(-1.))
                .block_mouse_except_scroll()
                .cursor_grab()
                .on_hover(move |inside, _, cx| {
                    hover.update(cx, |s, cx| {
                        s.hovered = *inside;
                        cx.notify();
                    });
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        app.cancel_history_jump();
                        start.update(cx, |s, cx| {
                            s.drag = None;
                            let Some(t) = Track::read(&list) else { return };
                            let y = e.position.y - list.viewport_bounds().top();
                            let position = t.position(&list);
                            list.scrollbar_drag_started();
                            let mut drag = Drag {
                                list: list.clone(),
                                grab: t.grab(y, position),
                                position,
                            };
                            if y < t.top(position) || y > t.top(position) + t.thumb {
                                drag.seek(e.position.y);
                            }
                            s.drag = Some(drag);
                            cx.notify();
                        });
                    }),
                )
                .when(highlighted, |bar| {
                    let middle = track.top(position) + track.thumb / 2.;
                    bar.child(
                        div()
                            .absolute()
                            .right(px(WIDTH + 3.))
                            .top(
                                (middle - px(11.))
                                    .clamp(px(0.), (track.length - px(16.)).max(px(0.))),
                            )
                            .h(px(22.))
                            .w(px(46.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .shadow_sm()
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.panel)
                            .text_size(px(typography::SMALL))
                            .text_color(readable_ink(colors.panel, colors.ink, colors.ink))
                            .child(format!("{percent:.0}%")),
                    )
                })
        })
        .on_mouse_up(MouseButton::Left, release.clone())
        .on_mouse_up_out(MouseButton::Left, release)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    // Capture moves outside the narrow rail, even if a fast drag
                    // leaves the hit target before the next frame.
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture || state.read(cx).drag.is_none() {
                            return;
                        }
                        state.update(cx, |s, cx| {
                            if e.dragging()
                                && let Some(drag) = &mut s.drag
                            {
                                drag.seek(e.position.y);
                            } else {
                                s.drag = None;
                            }
                            cx.notify();
                        });
                        cx.stop_propagation();
                    });
                    // The list has finished prepainting and released its layout borrow.
                    let resized = restore_height_hints(&paint_list, previous_width);
                    let actual = Track::read(&paint_list);
                    if resized || actual.is_some() != track.is_some() {
                        window.request_animation_frame();
                    }
                    let Some(actual) = actual else { return };
                    let position = dragging.unwrap_or_else(|| actual.position(&paint_list));
                    let width = px(if highlighted { 7. } else { 5. });
                    let origin = point(
                        bounds.left() + (bounds.size.width - width) / 2.,
                        bounds.top() + actual.top(position),
                    );
                    let tint = colors.ink.opacity(if highlighted { 0.72 } else { 0.46 });
                    window.paint_quad(
                        fill(Bounds::new(origin, size(width, actual.thumb)), tint)
                            .corner_radii(width / 2.),
                    );
                },
            )
            .size_full(),
        )
}

#[cfg(test)]
mod tests {
    use super::{Track, px, restore_height_hints};
    use gpui::{FollowMode, ListAlignment, ListOffset, ListState};

    #[test]
    fn restoring_missing_estimates_keeps_follow_and_scroll_anchors() {
        // The unlaid-out list starts at width zero with all heights unknown.
        let list = ListState::new(100, ListAlignment::Top, px(250.));
        list.set_follow_mode(FollowMode::Tail);
        assert!(restore_height_hints(&list, px(300.)));
        assert!(list.is_following_tail());
        assert!(list.max_offset_for_scrollbar().y > px(0.));
        let anchor = ListOffset {
            item_ix: 30,
            offset_in_item: px(12.),
        };
        list.scroll_to(anchor);
        assert!(restore_height_hints(&list, px(300.)));
        assert_eq!(list.logical_scroll_top(), anchor);
        assert!(!list.is_following_tail());
        assert!(!restore_height_hints(&list, px(0.)));
    }

    #[test]
    fn thumb_and_track_clicks_map_to_scrollable_distance() {
        let track = Track::new(px(600.), px(2400.)).unwrap();
        for position in [0., 0.5, 1.] {
            let y = track.top(position) + track.thumb * 0.8;
            assert!((track.seek(y, track.grab(y, position)) - position).abs() < 0.0001);
        }
        let grab = track.grab(px(300.), 0.);
        assert_eq!(grab, 0.5);
        assert!((track.seek(px(300.), grab) - 0.5).abs() < 0.0001);
        assert_eq!(track.seek(px(-50.), grab), 0.);
        assert_eq!(track.seek(px(800.), grab), 1.);
    }

    #[test]
    fn long_transcripts_have_a_grabbable_thumb_and_short_ones_hide_it() {
        assert!(Track::new(px(400.), px(0.)).is_none());
        assert!(Track::new(px(0.), px(800.)).is_none());
        let track = Track::new(px(400.), px(5_000_000.)).unwrap();
        assert!(track.thumb >= px(26.));
        assert_eq!(track.top(1.) + track.thumb, px(397.));
    }
}
