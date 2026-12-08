use roder_api::transcript::ToolResultRecord;

use super::TASK_LEDGER_TOOL_NAME;

const MAX_REMINDERS_WITHOUT_PROGRESS: u8 = 2;
const MAX_TODO_CONTEXT_CHARS: usize = 1500;

/// Follow the last successful todo update in this turn, not stale plans from
/// earlier requests. Keep it outside the transcript so compaction cannot lose it.
#[derive(Default)]
pub(super) struct TodoContinuation {
    snapshot: Option<(&'static str, String)>,
    reminders: u8,
    most_completed: usize,
}

impl TodoContinuation {
    pub(super) fn record_tool_result(&mut self, result: &ToolResultRecord) {
        let tool = match result.name.as_deref() {
            Some("update_plan") => "update_plan",
            Some(TASK_LEDGER_TOOL_NAME) => TASK_LEDGER_TOOL_NAME,
            _ => return,
        };
        if result.is_error {
            return;
        }

        // Both tools write the same checklist format used by the TUI panel.
        let mut completed = 0;
        let mut open = String::new();
        let mut chars_left = MAX_TODO_CONTEXT_CHARS;
        for line in result.result.lines().map(str::trim_start) {
            if line.starts_with("- completed: ") {
                completed += 1;
            } else if chars_left > 0
                && (line.starts_with("- pending: ") || line.starts_with("- in_progress: "))
            {
                let start = open.len();
                open.extend(line.chars().take(chars_left - 1));
                open.push('\n');
                chars_left -= open[start..].chars().count();
            }
        }
        if completed > self.most_completed {
            self.most_completed = completed;
            self.reminders = 0;
        }
        self.snapshot = (!open.is_empty()).then_some((tool, open));
    }

    pub(super) fn prompt(&self) -> Option<String> {
        let (tool, open) = self.snapshot.as_ref()?;
        (self.reminders < MAX_REMINDERS_WITHOUT_PROGRESS).then(|| {
            format!(
                "Unfinished todos: the latest checklist still has pending or in-progress work. \
                 Continue with the next authorized, in-scope action instead of just reporting \
                 it as a next step. Use `{tool}` to keep the checklist accurate and only mark \
                 work complete once verified. If no meaningful progress is possible without \
                 user input or an external change, explain the blocker rather than claiming \
                 completion.\n\nRemaining todos:\n{open}"
            )
        })
    }

    pub(super) fn record_reminder(&mut self) {
        self.reminders += 1;
    }
}
