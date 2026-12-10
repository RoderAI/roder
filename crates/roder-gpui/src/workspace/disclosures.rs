use super::*;
use roder_tui::{NativeToolCall, ToolTimelineStatus};

pub(super) fn remember_tool_group(
    disclosures: &mut std::collections::HashMap<String, bool>,
    calls: &[NativeToolCall],
) {
    if calls.len() < 2 {
        return;
    }
    // Seed the default once. Tool completion and the next call must not
    // collapse and reopen the group (or override a user's choice).
    disclosures
        .entry(format!("group/{}", calls[0].id))
        .or_insert_with(|| {
            calls
                .iter()
                .any(|call| call.status == ToolTimelineStatus::Running)
        });
}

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

#[cfg(test)]
mod tests {
    use super::{NativeToolCall, ToolTimelineStatus, remember_tool_group};

    fn call(id: &str, status: ToolTimelineStatus) -> NativeToolCall {
        NativeToolCall {
            id: id.into(),
            title: "Read".into(),
            subject: String::new(),
            input: String::new(),
            output: String::new(),
            status,
            color: ratatui::style::Color::Reset,
            shell: false,
            diff: Vec::new(),
        }
    }

    #[test]
    fn group_stays_open_between_calls_and_after_completion() {
        use ToolTimelineStatus::{Completed, Running};
        let mut states = Default::default();
        let mut calls = vec![call("first", Completed), call("second", Running)];
        remember_tool_group(&mut states, &calls);
        assert!(states["group/first"]);
        calls[1].status = Completed;
        remember_tool_group(&mut states, &calls);
        assert!(states["group/first"]);
        calls.push(call("third", Running));
        remember_tool_group(&mut states, &calls);
        assert!(states["group/first"]);
        calls[2].status = Completed;
        remember_tool_group(&mut states, &calls);
        assert!(states["group/first"]);
    }

    #[test]
    fn explicit_choice_and_historical_groups_stay_unchanged() {
        use ToolTimelineStatus::{Completed, Failed, Running};
        let mut states = Default::default();
        let mut calls = vec![call("first", Completed), call("second", Completed)];
        remember_tool_group(&mut states, &calls);
        assert!(!states["group/first"]);
        calls.push(call("third", Running));
        remember_tool_group(&mut states, &calls);
        assert!(!states["group/first"]);
        states.insert("group/first".into(), true);
        calls[2].status = Failed;
        remember_tool_group(&mut states, &calls);
        assert!(states["group/first"]);
        states.insert("group/first".into(), false);
        calls.push(call("fourth", Running));
        remember_tool_group(&mut states, &calls);
        assert!(!states["group/first"]);
    }

    #[test]
    fn single_call_does_not_seed_a_group_before_it_exists() {
        use ToolTimelineStatus::{Completed, Running};
        let mut states = Default::default();
        remember_tool_group(&mut states, &[]);
        remember_tool_group(&mut states, &[call("first", Completed)]);
        assert!(states.is_empty());
        remember_tool_group(
            &mut states,
            &[call("first", Completed), call("second", Running)],
        );
        assert!(states["group/first"]);
    }
}
