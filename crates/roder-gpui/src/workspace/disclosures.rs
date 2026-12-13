use super::*;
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
            tab.chat_scroll.remeasure_items(row..row + 1);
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
