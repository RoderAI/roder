//! Only completions are acknowledged locally. A prompt stays live until
//! the session resolves it, even after the user opens its thread.
use super::*;
use crate::icons::{Icon, Tip};
use crate::session::Completion;
use crate::theme::{ChromeColors, readable_ink};
use roder_tui::NativeAttention;

impl Completion {
    fn observe(&self, latest: Option<&str>) -> Self {
        match (self, latest) {
            (Self::Unknown, _) => Self::Seen(latest.map(str::to_owned)),
            (Self::Seen(previous), Some(id)) if previous.as_deref() == Some(id) => self.clone(),
            (_, Some(id)) => Self::Unread(id.to_owned()),
            // A partial snapshot during reconnect cannot retract a completion.
            (_, None) => self.clone(),
        }
    }

    fn acknowledge(&mut self) -> bool {
        if let Self::Unread(id) = self {
            *self = Self::Seen(Some(std::mem::take(id)));
            true
        } else {
            false
        }
    }
}

impl Tab {
    pub(super) fn completion_for(&self, frame: &NativeViewState) -> Completion {
        self.saved
            .as_ref()
            .filter(|s| s.thread == frame.session_thread_id && s.backend == frame.backend)
            .map_or(&Completion::Unknown, |s| &s.completion)
            .observe(frame.last_completed_turn.as_deref())
    }

    pub(super) fn alert(&self) -> Option<Alert> {
        if self.error.is_some() {
            return None;
        }
        let frame = self.frame.as_ref()?;
        let unread = self
            .saved
            .as_ref()
            .is_some_and(|s| matches!(s.completion, Completion::Unread(_)));
        Alert::for_thread(frame.attention, unread)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Alert {
    Request(NativeAttention),
    Completed,
}

impl Alert {
    fn for_thread(request: Option<NativeAttention>, unread: bool) -> Option<Self> {
        request
            .map(Self::Request)
            .or(unread.then_some(Self::Completed))
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Request(NativeAttention::Approval) => "Needs approval",
            Self::Request(NativeAttention::Question) => "Needs answer",
            Self::Completed => "Unread reply",
        }
    }

    pub(super) fn matches(self, query: &str) -> bool {
        self.label().to_lowercase().contains(query)
            || (self == Self::Request(NativeAttention::Question) && "question".contains(query))
    }

    fn mark(self, surface: Rgba, compact: bool) -> Div {
        let mark = div().flex_none().rounded_full();
        let (icon, tint, light, dark) = match self {
            Self::Completed => {
                return mark
                    .size(px(8.))
                    .bg(readable_ink(surface, rgb(0x409cff), rgb(0x007aff)));
            }
            Self::Request(NativeAttention::Approval) => {
                (Icon::Shield, 0x28ba58, 0x7de69d, 0x006f32)
            }
            Self::Request(NativeAttention::Question) => {
                (Icon::Question, 0xf2a522, 0xffd181, 0x874700)
            }
        };
        let bg = surface.blend(rgb(tint).opacity(0.17));
        let ink = readable_ink(bg, rgb(light), rgb(dark));
        let pill = mark.bg(bg).flex().items_center().justify_center();
        if compact {
            pill.size(px(21.)).child(icon.draw(ink).size(px(14.)))
        } else {
            pill.h(px(21.))
                .px(px(8.))
                .whitespace_nowrap()
                .text_size(px(11.5))
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .child(self.label())
        }
    }

    pub(super) fn badge(self, surface: Rgba) -> Div {
        if matches!(self, Self::Request(_)) {
            // Leave space for the bookmark and close controls on hover.
            div()
                .flex()
                .flex_none()
                .child(
                    self.mark(surface, false)
                        .group_hover("thread", |d| d.invisible().max_w_0().px_0()),
                )
                .child(
                    self.mark(surface, true)
                        .invisible()
                        .max_w_0()
                        .group_hover("thread", |d| d.visible().max_w(px(21.))),
                )
        } else {
            self.mark(surface, false)
        }
    }

    pub(super) fn project_button(
        self,
        tab: &Tab,
        active: bool,
        c: ChromeColors,
        cx: &Context<Workspace>,
    ) -> Stateful<Div> {
        let id = tab.id;
        let tip = format!("{} · {}", self.label(), tab.title());
        let surface = if active { c.selected } else { c.panel };
        div()
            .id(("project-alert", tab.project_id))
            .role(Role::Button)
            .aria_label(tip.clone())
            .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded_full()
            .hover(|d| d.bg(c.ink.opacity(0.1)))
            .child(self.mark(surface, true))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_thread_row(id, w, cx);
            }))
    }
}

// Tab IDs are stable across project moves. Start after the current thread
// and wrap, preferring outstanding requests in other threads to unread replies.
pub(super) fn next_alert<'a>(
    candidates: impl Iterator<Item = (&'a Tab, Alert)>,
    active: usize,
    project: Option<usize>,
) -> Option<(&'a Tab, Alert)> {
    candidates
        .filter(|(tab, _)| project.is_none_or(|id| tab.project_id == id))
        .min_by_key(|(tab, alert)| {
            (
                tab.id == active,
                *alert == Alert::Completed,
                tab.id <= active,
                tab.id,
            )
        })
}

impl Workspace {
    pub(super) fn alert_target(&self, project: Option<usize>) -> Option<(&Tab, Alert)> {
        next_alert(
            self.tabs.iter().filter_map(|tab| Some((tab, tab.alert()?))),
            self.active,
            project,
        )
    }

    pub(super) fn open_thread_row(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == id)
            && tab.alert() == Some(Alert::Completed)
        {
            tab.latest();
        }
        self.activate(id, w, cx);
        self.hide_compact_sidebar(w, cx);
    }

    pub(super) fn mark_visible_reply_read(&mut self, window: &Window) {
        if self.switcher.is_some() || !window.is_window_active() || !window.is_visible() {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active)
            && tab.alert() == Some(Alert::Completed)
            && let Some(f) = &tab.frame
            && f.panel.is_none()
            && f.palette.is_none()
            && f.thread_id == f.session_thread_id
            && (tab.chat_scroll.is_following_tail()
                || tab.chat_scroll.is_scrolled_to_end() == Some(true))
            && let Some(saved) = &mut tab.saved
            && saved.completion.acknowledge()
        {
            self.persist();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Alert, Completion, NativeAttention};

    #[test]
    fn resumed_history_is_quiet_until_a_new_completion_arrives() {
        let seen = Completion::Unknown.observe(Some("old"));
        assert_eq!(seen, Completion::Seen(Some("old".into())));
        assert_eq!(seen.observe(None).observe(Some("old")), seen);
        let mut unread = seen.observe(Some("new"));
        assert_eq!(unread, Completion::Unread("new".into()));
        assert_eq!(unread.observe(None).observe(Some("new")), unread);
        assert!(unread.acknowledge());
        assert!(!unread.acknowledge());
        assert_eq!(
            unread.observe(Some("new")),
            Completion::Seen(Some("new".into()))
        );
    }

    #[test]
    fn first_turn_can_finish_while_detached_and_stay_unread_through_relaunch() {
        let restore = |state: Completion| {
            let saved = serde_json::to_vec(&state).unwrap();
            serde_json::from_slice::<Completion>(&saved).unwrap()
        };
        let baseline = restore(Completion::Unknown.observe(None));
        let unread = restore(baseline.observe(Some("first")));
        assert_eq!(
            unread.observe(Some("first")),
            Completion::Unread("first".into())
        );
        assert_eq!(
            unread.observe(Some("second")),
            Completion::Unread("second".into())
        );
    }

    #[test]
    fn pending_requests_take_precedence_and_are_searchable_even_after_reading() {
        for (request, query) in [
            (NativeAttention::Approval, "approval"),
            (NativeAttention::Question, "question"),
        ] {
            let alert = Alert::Request(request);
            assert!(alert.matches(query));
            assert_eq!(Alert::for_thread(Some(request), true), Some(alert));
            assert_eq!(Alert::for_thread(Some(request), false), Some(alert));
        }
        assert_eq!(Alert::for_thread(None, true), Some(Alert::Completed));
        assert_eq!(Alert::for_thread(None, false), None);
    }
}
