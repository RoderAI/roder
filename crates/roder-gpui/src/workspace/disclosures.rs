use super::*;
use crate::theme::ChromeColors;
use std::collections::HashSet;

fn remember(opened: &mut HashSet<String>, key: String, open: bool, single: bool) {
    let mut update = |key: String| {
        if open {
            opened.insert(key);
        } else {
            opened.remove(&key);
        }
    };
    // A second call can arrive while the first is being inspected. Keep the
    // new group open. Once grouped, each child toggles independently.
    if single && let Some(id) = key.strip_prefix("call/") {
        update(format!("group/{id}"));
    }
    update(key);
}

impl Workspace {
    pub(crate) fn transcript_button(
        &self,
        id: impl Into<ElementId>,
        name: String,
        c: ChromeColors,
    ) -> Stateful<Div> {
        let composer = self.focus.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded(px(8.))
            .border_1()
            .border_color(transparent_black())
            .focusable()
            .tab_stop(true)
            .focus_visible(move |s| s.border_color(c.ink))
            .hover(move |s| s.bg(c.ink.opacity(0.06)))
            .active(move |s| s.bg(c.ink.opacity(0.1)))
            .on_key_down(move |e, w, cx| {
                // A keyboard jump can remove this button from the virtual
                // list. Keep subsequent shortcuts routed to the workspace.
                let key = e.keystroke.key.as_str();
                let mods = e.keystroke.modifiers;
                if matches!(key, "pageup" | "pagedown")
                    || mods.platform
                        && (matches!(key, "home" | "end")
                            || mods.alt && matches!(key, "up" | "down"))
                {
                    w.focus(&composer, cx);
                    return;
                }
                match key {
                    "tab" if e.keystroke.modifiers.control => return,
                    "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
                    "up" => w.focus_prev(cx),
                    "tab" | "down" => w.focus_next(cx),
                    "escape" => w.focus(&composer, cx),
                    // GPUI activates focused buttons on key release.
                    "enter" | "space" => return cx.stop_propagation(),
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
            })
    }

    pub(crate) fn disclosure(&self, key: &str) -> bool {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)
            .is_some_and(|t| t.disclosures.contains(key))
    }

    pub(crate) fn set_disclosure(
        &mut self,
        key: String,
        open: bool,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            let single = tab
                .frame
                .as_ref()
                .and_then(|f| f.messages.get(row))
                .is_some_and(|m| m.tools.len() == 1);
            remember(&mut tab.disclosures, key, open, single);
            // Keep the disclosure under the pointer as its children change the row height.
            tab.chat_scroll.pause_following_tail();
            if let Some(index) = tab.history.visible_index(row) {
                tab.chat_scroll.remeasure_items(index..index + 1);
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HashSet, remember};

    #[test]
    fn inspecting_the_first_call_survives_grouping_and_children_toggle_independently() {
        let mut opened = HashSet::new();
        remember(&mut opened, "call/first".into(), true, true);
        assert!(opened.contains("group/first"));
        remember(&mut opened, "call/first".into(), false, false);
        assert!(opened.contains("group/first"));
        assert!(!opened.contains("call/first"));
        remember(&mut opened, "group/first".into(), false, false);
        assert!(opened.is_empty());
    }
}
