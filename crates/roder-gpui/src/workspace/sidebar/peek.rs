//! A transient thread pane that never updates the saved docking preference.
use crate::icons::{Icon, button};
use crate::theme::ChromeColors;
use crate::workspace::{Project, Workspace};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

const REVEAL: Duration = Duration::from_millis(105);
const GRACE: Duration = Duration::from_millis(65);
const SLIDE_IN: Duration = Duration::from_millis(140);
const SLIDE_OUT: Duration = Duration::from_millis(100);
const LEFT: f32 = 6.;
const TOP: f32 = 8.;
const HANDLE: f32 = 24.;
pub(super) const PANE_WIDTH: f32 = 300.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Toolbar,
    Handle,
    Edge,
    Pane,
}

#[derive(Default)]
pub(in crate::workspace) struct Peek {
    open: bool,
    slide: Option<(Instant, f32)>,
    hovered: Option<Zone>,
    timer: Option<Task<()>>,
}

impl Peek {
    pub(in crate::workspace) const RAIL_INSET: f32 = TOP + HANDLE + 4.;

    pub(in crate::workspace) fn is_open(&self) -> bool {
        self.open
    }

    pub(in crate::workspace) fn captures_escape(&self) -> bool {
        self.open || self.timer.is_some()
    }

    fn progress(&self, now: Instant) -> f32 {
        let end = if self.open { 1. } else { 0. };
        let Some((start, from)) = self.slide else {
            return end;
        };
        let duration = if self.open { SLIDE_IN } else { SLIDE_OUT };
        let t = now.duration_since(start).as_secs_f32() / duration.as_secs_f32();
        if t >= 1. {
            return end;
        }
        if self.open {
            1. - (1. - from) * (1. - t).powi(3)
        } else {
            from * (1. - t * t * (3. - 2. * t))
        }
    }

    fn transition(&mut self, open: bool, now: Instant, reduce_motion: bool) {
        self.timer = None;
        if self.open != open {
            // Reverse in place if the pointer comes back mid-slide.
            self.slide = (!reduce_motion).then(|| (now, self.progress(now)));
            self.open = open;
        }
    }

    fn track(&mut self, zone: Zone, inside: bool) -> bool {
        // GPUI can deliver the new region's enter before the old one's leave.
        if !inside && self.hovered != Some(zone) {
            return false;
        }
        self.hovered = inside.then_some(zone);
        self.timer = None;
        self.open != inside
    }
}

impl Workspace {
    pub(in crate::workspace) fn peek_layout(&mut self, window: &mut Window) -> Option<f32> {
        if !self.can_peek() {
            self.sidebar_peek = Peek::default();
            return None;
        }
        let peek = &mut self.sidebar_peek;
        let progress = peek.progress(Instant::now());
        if (peek.open && progress < 1.) || (!peek.open && progress > 0.) {
            window.request_animation_frame();
        } else {
            peek.slide = None;
        }
        Some(progress)
    }

    pub(in crate::workspace) fn dismiss_peek(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.sidebar_peek).open {
            cx.notify();
        }
    }

    pub(in crate::workspace) fn slide_peek_out(&mut self, cx: &mut Context<Self>) {
        self.sidebar_peek
            .transition(false, Instant::now(), cx.reduce_motion());
        cx.notify();
    }

    pub(in crate::workspace) fn can_peek(&self) -> bool {
        !self.sidebar_visible
            && self.sidebar_slide.is_none()
            && (self.project_menu.is_none() || self.peeking_thread_menu())
            && self.prefix.is_none()
            && self.editor().is_some()
    }

    fn peeking_thread_menu(&self) -> bool {
        self.sidebar_peek.open
            && self
                .project_menu
                .as_ref()
                .is_some_and(|menu| menu.is_thread())
    }

    fn show_peek(&mut self, cx: &mut Context<Self>) {
        self.sidebar_peek
            .transition(true, Instant::now(), cx.reduce_motion());
        self.refresh_history();
        self.reveal_selection();
        cx.notify();
    }

    fn peek_hover(&mut self, zone: Zone, inside: bool, w: &Window, cx: &mut Context<Self>) {
        if inside && (!self.can_peek() || !w.is_window_active()) {
            return;
        }
        if !self.sidebar_peek.track(zone, inside) {
            return;
        }
        if inside && self.sidebar_peek.progress(Instant::now()) > 0. {
            self.sidebar_peek
                .transition(true, Instant::now(), cx.reduce_motion());
            cx.notify();
            return;
        }
        let delay = match (inside, zone) {
            (false, _) => GRACE,
            (true, Zone::Handle) => Duration::from_millis(45),
            _ => REVEAL,
        };
        self.sidebar_peek.timer = Some(cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(delay).await;
                let retry = this.update_in(cx, |app, w, cx| {
                    // Drags and the context menu can temporarily take hover
                    // away from the pane while the user is still working in it.
                    if !inside && (cx.has_active_drag() || app.peeking_thread_menu()) {
                        return true;
                    }
                    if !inside {
                        app.slide_peek_out(cx);
                    } else if app.can_peek() && w.is_window_active() && !cx.has_active_drag() {
                        app.show_peek(cx);
                    } else {
                        app.dismiss_peek(cx);
                    }
                    false
                });
                if !matches!(retry, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub(in crate::workspace) fn sidebar_button(
        &self,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = if self.sidebar_visible {
            crate::input::shortcut("Collapse threads (⌘B)", "Collapse threads (Ctrl+B)")
        } else {
            crate::input::shortcut(
                "Hover to preview threads · Click to dock (⌘B)",
                "Hover to preview threads · Click to dock (Ctrl+B)",
            )
        };
        button("threads", Icon::Sidebar, "Threads", tip, c)
            .when(self.sidebar_peek.open, |d| d.bg(c.selected))
            .aria_expanded(self.sidebar_visible || self.sidebar_peek.open)
            .aria_keyshortcuts(crate::input::shortcut("Meta+B", "Control+B"))
            .on_hover(cx.listener(|app, inside: &bool, w, cx| {
                app.peek_hover(Zone::Toolbar, *inside, w, cx);
            }))
            .on_click(cx.listener(|app, _, w, cx| app.toggle_sidebar(w, cx)))
    }

    pub(in crate::workspace) fn with_thread_peek(
        &self,
        body: Div,
        project: &Project,
        c: ChromeColors,
        progress: f32,
        cx: &Context<Self>,
    ) -> Div {
        let edge = div()
            .id("thread-peek-edge")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(8.))
            .on_hover(cx.listener(|app, inside: &bool, w, cx| {
                app.peek_hover(Zone::Edge, *inside, w, cx);
            }));
        let handle = div()
            .id("thread-peek-handle")
            .role(Role::Button)
            .aria_label("Preview threads")
            .aria_description("Hover to preview project threads")
            .aria_expanded(self.sidebar_peek.open)
            .absolute()
            .top(px(TOP))
            .left(px(LEFT))
            .size(px(HANDLE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .bg(c.panel)
            .border_1()
            .border_color(c.border)
            .occlude()
            .cursor_pointer()
            .hover(|d| d.bg(c.selected))
            .child(Icon::SidebarPeek.draw(c.ink).size(px(17.)))
            .on_hover(cx.listener(|app, inside: &bool, w, cx| {
                app.peek_hover(Zone::Handle, *inside, w, cx);
            }))
            .on_click(cx.listener(|app, _, _, cx| app.show_peek(cx)));
        // Leave the hover target mounted until the moving pane takes over.
        body.child(edge)
            .child(handle.opacity(1. - progress))
            .when(progress > 0., |body| {
                let pane = self
                    .floating_thread_pane(project, c, cx)
                    .id("floating-thread-pane")
                    .role(Role::Group)
                    .aria_label("Floating project threads")
                    .occlude()
                    .on_hover(cx.listener(|app, inside: &bool, w, cx| {
                        app.peek_hover(Zone::Pane, *inside, w, cx);
                    }))
                    .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                        if !app.peeking_thread_menu() {
                            app.slide_peek_out(cx);
                        }
                    }));
                // Move the whole pane, keeping its width fixed as it slides.
                let offset = px((PANE_WIDTH + LEFT) * (1. - progress));
                body.child(
                    div()
                        .absolute()
                        .top(px(TOP))
                        .bottom(px(8.))
                        .left(px(LEFT) - offset)
                        .right(px(10.) + offset)
                        .flex()
                        .items_start()
                        .child(pane.opacity(0.55 + 0.45 * progress)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Instant, Peek, SLIDE_IN, SLIDE_OUT, Zone};

    #[test]
    fn sliding_reverses_from_the_current_position_without_a_jump() {
        let mut peek = Peek::default();
        let start = Instant::now();
        peek.transition(true, start, false);
        assert_eq!(peek.progress(start), 0.);
        let midway = start + SLIDE_IN / 2;
        let opening = peek.progress(midway);
        assert!(opening > 0.5 && opening < 1.);
        peek.transition(false, midway, false);
        assert_eq!(peek.progress(midway), opening);
        let back = midway + SLIDE_OUT / 2;
        let closing = peek.progress(back);
        assert!(closing > 0. && closing < opening);
        peek.transition(true, back, false);
        assert_eq!(peek.progress(back), closing);
        let fully_open = back + SLIDE_IN;
        assert_eq!(peek.progress(fully_open), 1.);
        peek.transition(false, fully_open, false);
        assert_eq!(peek.progress(fully_open + SLIDE_OUT), 0.);
    }

    #[test]
    fn reduced_motion_skips_both_transitions() {
        let mut peek = Peek::default();
        let now = Instant::now();
        peek.transition(true, now, true);
        assert_eq!(peek.progress(now), 1.);
        peek.transition(false, now, true);
        assert_eq!(peek.progress(now), 0.);
    }

    #[test]
    fn hover_handoff_keeps_the_pane_open_in_either_event_order() {
        for trigger in [Zone::Toolbar, Zone::Edge, Zone::Handle] {
            let mut peek = Peek::default();
            assert!(peek.track(trigger, true));
            peek.open = true;
            assert!(!peek.track(Zone::Pane, true));
            assert!(!peek.track(trigger, false));
            assert!(peek.track(Zone::Pane, false));
            assert!(!peek.track(trigger, true));
            assert!(peek.track(trigger, false));
            assert!(!peek.track(Zone::Pane, true));
            assert!(peek.track(Zone::Pane, false));
        }
    }

    #[test]
    fn crossing_the_edge_without_lingering_cancels_reveal() {
        let mut peek = Peek::default();
        assert!(peek.track(Zone::Edge, true));
        assert!(!peek.track(Zone::Edge, false));
        assert!(peek.hovered.is_none());
        assert!(!peek.captures_escape());
    }
}
