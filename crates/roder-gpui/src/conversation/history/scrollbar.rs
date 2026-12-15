//! A narrow thumb with a wider hit target. The list owns all scroll offsets.
use crate::theme::{ChromeColors, readable_ink};
use crate::typography;
use crate::workspace::{Extent, History, Workspace};
use gpui::{prelude::*, *};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_millis(650);
const FADE: Duration = Duration::from_millis(180);

fn opacity(elapsed: Option<Duration>, highlighted: bool, reduced_motion: bool) -> f32 {
    if highlighted || elapsed.is_some_and(|age| age < HOLD) {
        return 1.;
    }
    match elapsed {
        Some(age) if !reduced_motion && age < HOLD + FADE => {
            1. - (age - HOLD).as_secs_f32() / FADE.as_secs_f32()
        }
        _ => 0.,
    }
}

pub(in crate::conversation) const WIDTH: f32 = 14.;
const TOP_INSET: f32 = 3.;
// Keep the rounded end of the thumb inside the window's curved corner.
const BOTTOM_INSET: f32 = 8.;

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
    // The track extends past the composer. Only the part of the transcript
    // visible above it counts toward the fraction shown by the thumb.
    fn new(height: Pixels, viewport: Pixels, max: Pixels) -> Option<Self> {
        let length = height - px(TOP_INSET + BOTTOM_INSET);
        if max <= px(0.) || viewport <= px(0.) || length <= px(2.) {
            return None;
        }
        let thumb = (length * (viewport / (viewport + max)))
            .clamp(px(26.).min(length / 2.), length - px(1.));
        Some(Self { length, thumb, max })
    }

    fn read(list: &ListState, bounds: Bounds<Pixels>, extent: &Extent) -> Option<Self> {
        Self::new(
            bounds.size.height,
            list.viewport_bounds().size.height,
            extent.max_offset(list),
        )
    }

    fn position(self, list: &ListState) -> f32 {
        if list.is_following_tail() {
            1.
        } else {
            let remaining =
                list.max_offset_for_scrollbar().y + list.scroll_px_offset_for_scrollbar().y;
            (1. - remaining / self.max).clamp(0., 1.)
        }
    }

    fn top(self, position: f32) -> Pixels {
        px(TOP_INSET) + (self.length - self.thumb) * position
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
        ((y - px(TOP_INSET) - self.thumb * grab) / (self.length - self.thumb)).clamp(0., 1.)
    }
}

#[derive(Default)]
struct State {
    wake_pending: Cell<bool>,
    bounds: Cell<Bounds<Pixels>>,
    hovered: bool,
    drag: Option<Drag>,
}

struct Drag {
    list: ListState,
    extent: Rc<Extent>,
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
    fn seek(&mut self, y: Pixels, bounds: Bounds<Pixels>) {
        if let Some(track) = Track::read(&self.list, bounds, &self.extent) {
            self.position = track.seek(y - bounds.top(), self.grab);
            self.extent.scroll_to(&self.list, self.position);
        }
    }
}

pub(in crate::conversation) fn view(
    thread_id: &str,
    scroll: &ListState,
    history: &History,
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let last_scroll = &history.last_scroll;
    let extent = history.extent.clone();
    let key = SharedString::from(format!("history-scrollbar-{thread_id}"));
    let state = window.use_keyed_state(key, cx, |_, _| State::default());
    let model = state.read(cx);
    let dragging = model.drag.as_ref().map(|drag| drag.position);
    let highlighted = model.hovered || dragging.is_some();
    let elapsed = last_scroll.get().map(|time| time.elapsed());
    let alpha = opacity(elapsed, highlighted, cx.reduce_motion());
    // Sleep through the hold interval, then repaint only during the fade.
    if !highlighted && let Some(age) = elapsed {
        if age < HOLD && !model.wake_pending.replace(true) {
            let weak = state.downgrade();
            cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(HOLD - age).await;
                let _ = owner.update(cx, |_, cx| {
                    if let Some(state) = weak.upgrade() {
                        state.read(cx).wake_pending.set(false);
                        cx.notify();
                    }
                });
            })
            .detach();
        } else if age >= HOLD && alpha > 0. {
            window.request_animation_frame();
        }
    }
    let previous_width = scroll.viewport_bounds().size.width;
    let bounds = model.bounds.get();
    let track = Track::read(scroll, bounds, &extent);
    let position = dragging
        .or(extent.pending())
        .unwrap_or_else(|| track.map_or(0., |t| t.position(scroll)));
    let percent = (position * 100.).round();
    let list = scroll.clone();
    let measured = state.clone();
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
    let paint_extent = extent.clone();
    let drag_extent = extent.clone();
    let adjust = |direction: f32| {
        let list = scroll.clone();
        let extent = extent.clone();
        let last_scroll = last_scroll.clone();
        move |_: Option<&gpui::accesskit::ActionData>, window: &mut Window, _: &mut App| {
            if let Some(track) = Track::read(&list, bounds, &extent) {
                let next = (extent.pending().unwrap_or_else(|| track.position(&list))
                    + direction * 0.01)
                    .clamp(0., 1.);
                extent.scroll_to(&list, next);
                last_scroll.set(Some(Instant::now()));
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
                            let bounds = s.bounds.get();
                            let Some(t) = Track::read(&list, bounds, &drag_extent) else {
                                return;
                            };
                            let y = e.position.y - bounds.top();
                            let position = t.position(&list);
                            list.scrollbar_drag_started();
                            let mut drag = Drag {
                                list: list.clone(),
                                extent: drag_extent.clone(),
                                grab: t.grab(y, position),
                                position,
                            };
                            if y < t.top(position) || y > t.top(position) + t.thumb {
                                drag.seek(e.position.y, bounds);
                            }
                            s.drag = Some(drag);
                            cx.notify();
                        });
                    }),
                )
                .when(highlighted, |bar| {
                    let middle = track.top(position) + track.thumb / 2.;
                    // Leave the composer actions and jump arrow unobstructed.
                    let label_bottom = bounds.size.height - px(60.);
                    bar.child(
                        div()
                            .absolute()
                            .right(px(WIDTH + 3.))
                            .top(
                                (middle - px(11.))
                                    .clamp(px(0.), (label_bottom - px(22.)).max(px(0.))),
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
                move |bounds, _, cx| measured.read(cx).bounds.set(bounds),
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
                                drag.seek(e.position.y, bounds);
                            } else {
                                s.drag = None;
                            }
                            cx.notify();
                        });
                        cx.stop_propagation();
                    });
                    // The list has finished prepainting and released its layout borrow.
                    let resized = restore_height_hints(&paint_list, previous_width);
                    let actual = Track::read(&paint_list, bounds, &paint_extent);
                    if resized || actual.is_some() != track.is_some() {
                        window.request_animation_frame();
                    }
                    let Some(actual) = actual else { return };
                    if alpha == 0. {
                        return;
                    }
                    let position = dragging
                        .or(paint_extent.pending())
                        .unwrap_or_else(|| actual.position(&paint_list));
                    let width = px(if highlighted { 7. } else { 5. });
                    let origin = point(
                        bounds.left() + (bounds.size.width - width) / 2.,
                        bounds.top() + actual.top(position),
                    );
                    let tint = colors
                        .ink
                        .opacity(alpha * if highlighted { 0.72 } else { 0.46 });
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
    use super::{FADE, HOLD, Track, opacity, px, restore_height_hints};
    use gpui::{FollowMode, ListAlignment, ListOffset, ListState};

    #[test]
    fn idle_thumb_hides_unless_hovered_or_dragged() {
        assert_eq!(opacity(None, false, false), 0.);
        assert_eq!(opacity(Some(HOLD / 2), false, false), 1.);
        assert_eq!(opacity(Some(HOLD + FADE / 2), false, false), 0.5);
        assert_eq!(opacity(Some(HOLD + FADE), false, false), 0.);
        assert_eq!(opacity(Some(HOLD + FADE), true, false), 1.);
        assert_eq!(opacity(Some(HOLD), false, true), 0.);
    }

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
        let track = Track::new(px(605.), px(450.), px(2400.)).unwrap();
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
    fn composer_changes_the_visible_fraction_but_not_the_end_of_the_track() {
        for viewport in [450., 300.] {
            let track = Track::new(px(611.), px(viewport), px(1800. - viewport)).unwrap();
            assert_eq!(track.thumb, px(viewport / 3.));
            assert_eq!(track.top(1.) + track.thumb, px(603.));
            assert_eq!(track.seek(px(603.), 1.), 1.);
        }
    }

    #[test]
    fn long_transcripts_have_a_grabbable_thumb_and_short_ones_hide_it() {
        assert!(Track::new(px(400.), px(250.), px(0.)).is_none());
        assert!(Track::new(px(0.), px(250.), px(800.)).is_none());
        assert!(Track::new(px(400.), px(0.), px(800.)).is_none());
        let track = Track::new(px(400.), px(250.), px(5_000_000.)).unwrap();
        assert!(track.thumb >= px(26.));
        assert_eq!(track.top(1.) + track.thumb, px(392.));
    }
}
