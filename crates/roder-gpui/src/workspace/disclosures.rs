use super::*;

impl Workspace {
    pub(crate) fn disclosure(&self, key: &str, default: bool) -> bool {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.disclosures.get(key).copied())
            .unwrap_or(default)
    }

    pub(crate) fn set_disclosure(
        &mut self,
        key: String,
        open: bool,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            tab.disclosures.insert(key, open);
            // Keep the disclosure under the pointer as its children change the row height.
            tab.chat_scroll.pause_following_tail();
            tab.chat_scroll.remeasure_items(row..row + 1);
            cx.notify();
        }
    }
}
