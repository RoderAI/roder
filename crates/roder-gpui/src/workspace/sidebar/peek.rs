//! A transient thread pane that never updates the saved docking preference.
use crate::icons::{Icon, button};
use crate::theme::ChromeColors;
use crate::workspace::{Project, Workspace};
use gpui::{prelude::*, *};
use std::time::Duration;

const REVEAL: Duration = Duration::from_millis(170);
const GRACE: Duration = Duration::from_millis(260);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Toolbar,
    Edge,
    Pane,
}

#[derive(Default)]
pub(in crate::workspace) struct Peek {
    open: bool,
    hovered: Option<Zone>,
    timer: Option<Task<()>>,
}

impl Peek {
    pub(in crate::workspace) fn is_open(&self) -> bool {
        self.open
    }

    pub(in crate::workspace) fn captures_escape(&self) -> bool {
        self.open || self.timer.is_some()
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
    pub(in crate::workspace) fn dismiss_peek(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.sidebar_peek).open {
            cx.notify();
        }
    }

    fn can_peek(&self) -> bool {
        !self.sidebar_visible
            && self.sidebar_slide.is_none()
            && self.switcher.is_none()
            && self.project_menu.is_none()
    }

    fn peek_hover(&mut self, zone: Zone, inside: bool, w: &Window, cx: &mut Context<Self>) {
        if inside && (!self.can_peek() || !w.is_window_active()) {
            return;
        }
        if !self.sidebar_peek.track(zone, inside) {
            return;
        }
        let delay = if inside { REVEAL } else { GRACE };
        self.sidebar_peek.timer = Some(cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(delay).await;
                let retry = this.update_in(cx, |app, w, cx| {
                    // GPUI suspends hover while dragging. Keep the drop targets
                    // mounted until the drag ends or the pointer returns.
                    if !inside && cx.has_active_drag() {
                        return true;
                    }
                    if inside && app.can_peek() && w.is_window_active() && !cx.has_active_drag() {
                        app.sidebar_peek.timer = None;
                        app.sidebar_peek.open = true;
                        app.refresh_history();
                        app.reveal_selection();
                        cx.notify();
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
        cx: &Context<Self>,
    ) -> Div {
        if !self.can_peek() {
            return body;
        }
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
        body.child(edge).when(self.sidebar_peek.open, |body| {
            let pane = self
                .floating_thread_pane(project, c, cx)
                .id("floating-thread-pane")
                .role(Role::Group)
                .aria_label("Floating project threads")
                .occlude()
                .on_hover(cx.listener(|app, inside: &bool, w, cx| {
                    app.peek_hover(Zone::Pane, *inside, w, cx);
                }))
                .on_mouse_down_out(cx.listener(|app, _, _, cx| app.dismiss_peek(cx)));
            body.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .bottom(px(8.))
                    .left(px(10.))
                    .right(px(10.))
                    .flex()
                    .items_start()
                    .child(crate::motion::fade_in(pane, "thread-peek-enter")),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Peek, Zone};

    #[test]
    fn hover_handoff_keeps_the_pane_open_in_either_event_order() {
        for trigger in [Zone::Toolbar, Zone::Edge] {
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
