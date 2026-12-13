use crate::app::{
    AgentBackendChoice, AppClient, TerminalProgress, TuiApp, WaitKind, reasoning_heading_from_delta,
};
use roder_api::inference::InferenceEvent;
use roder_api::lifecycle::{
    TurnCleanupState, TurnLifecycleRecord, TurnLifecycleSnapshot, TurnLifecycleState,
};
use roder_protocol::{Item, Thread};

/// At most one line of a possible TUI heading, even on very long streams.
const HEADING_LIMIT: usize = 512;

#[derive(Default)]
pub(in crate::app) struct WorkingStatus {
    cleanup: Option<&'static str>,
    caption: Option<String>,
    pending: String,
    skip_line: bool,
    heading: Option<String>,
    summary: Option<String>,
}

impl WorkingStatus {
    pub(in crate::app) fn terminal_label(&self) -> Option<&str> {
        self.cleanup
            .or(self.caption.as_deref())
            .or(self.heading.as_deref())
    }

    pub(in crate::app) fn lifecycle(&mut self, record: &TurnLifecycleRecord) {
        self.cleanup = match (record.state, record.cleanup) {
            (TurnLifecycleState::InterruptRequested, TurnCleanupState::TimedOut) => {
                Some("Cleanup timed out — recovery needed")
            }
            (TurnLifecycleState::InterruptRequested, _) => {
                Some("Interrupt requested — cleaning up")
            }
            (TurnLifecycleState::RecoveryNeeded, _) => Some("Recovery needed"),
            _ => None,
        };
    }

    pub(in crate::app) fn observe(&mut self, event: &InferenceEvent, backend: AgentBackendChoice) {
        match event {
            InferenceEvent::ProviderMetadata(metadata)
                if backend == AgentBackendChoice::ClaudeCode =>
            {
                if let Some(caption) = metadata["claude_code_working_status"].as_str() {
                    self.caption = summary_line(caption);
                }
            }
            InferenceEvent::ReasoningDelta(delta) => self.push_delta(&delta.text),
            InferenceEvent::OutputItemCompleted(item) if item["type"] == "reasoning" => {
                self.reset_line();
                if let Some(summary) = item["summary"].as_array().and_then(|blocks| {
                    blocks
                        .iter()
                        .rev()
                        .filter(|block| block["type"] == "summary_text")
                        .filter_map(|block| block["text"].as_str())
                        .find_map(summary_line)
                }) {
                    self.summary = Some(summary);
                }
            }
            InferenceEvent::MessageDelta(_)
            | InferenceEvent::ToolCallStarted(_)
            | InferenceEvent::Completed(_) => self.reset_line(),
            _ => {}
        }
    }

    fn reset_line(&mut self) {
        self.pending.clear();
        self.skip_line = false;
    }

    /// Deltas can contain both summaries and unlabelled reasoning. Only promote
    /// the same standalone bold heading used by the terminal working indicator.
    pub(in crate::app) fn push_delta(&mut self, delta: &str) {
        for part in delta.split_inclusive('\n') {
            // Inline emphasis can arrive at the start of an arbitrary chunk.
            // Once a line contains prose, ignore it until the next newline.
            if !self.skip_line {
                let part = if self.pending.is_empty() {
                    part.trim_start()
                } else {
                    part
                };
                if (self.pending.is_empty() && !part.is_empty() && !part.starts_with('*'))
                    || self.pending.len().saturating_add(part.len()) > HEADING_LIMIT
                {
                    self.skip_line = true;
                } else {
                    self.pending.push_str(part);
                    if let Some(heading) = reasoning_heading_from_delta(&self.pending) {
                        self.heading = Some(heading);
                        self.summary = None;
                        self.skip_line = true;
                    }
                }
            }
            if part.ends_with('\n') {
                self.reset_line();
            }
        }
    }

    pub(in crate::app) fn resume(&mut self, thread: &Thread, lifecycle: &TurnLifecycleSnapshot) {
        let Some(active) = thread.status.active_turn_id.as_ref() else {
            // A recovered turn no longer has an active id. Match the same
            // unresolved records used by the thread-resume warning.
            if let Some(record) = lifecycle
                .records
                .iter()
                .find(|r| r.thread_id == thread.id && r.state == TurnLifecycleState::RecoveryNeeded)
            {
                self.lifecycle(record);
            }
            return;
        };
        if let Some(record) = lifecycle
            .records
            .iter()
            .rev()
            .find(|record| record.thread_id == thread.id && &record.turn_id == active)
        {
            self.lifecycle(record);
        }
        let Some(turn) = thread
            .turns
            .as_deref()
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|turn| &turn.id == active)
        else {
            return;
        };
        self.summary = turn.items.iter().rev().find_map(|item| {
            let Item::Reasoning { summary, .. } = item else {
                return None;
            };
            summary.iter().rev().find_map(|text| summary_line(text))
        });
    }
}

/// Only called with explicitly identified public summaries and progress captions.
fn summary_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(reasoning_heading_from_delta(line).unwrap_or_else(|| crate::app::truncate(line, 160)))
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn native_status(&self, wait: Option<WaitKind>) -> (&str, bool) {
        let status = &self.working_status;
        let progress = wait.map_or(self.progress.desired(), TerminalProgress::Paused);
        match progress {
            TerminalProgress::Paused(WaitKind::Question) => ("Awaiting answer", false),
            TerminalProgress::Paused(WaitKind::Permission) => ("Awaiting approval", false),
            _ if self.active_turn_id.is_none() && self.turn_request_pending() => ("Starting", true),
            TerminalProgress::Error => ("Turn failed", false),
            _ if let Some(cleanup) = status.cleanup => (cleanup, false),
            _ if self.compaction_active => ("Compacting context", true),
            _ if self.active_turn_id.is_some() => (
                status
                    .caption
                    .as_deref()
                    .or(status.summary.as_deref())
                    .or(status.heading.as_deref())
                    .unwrap_or("Thinking"),
                true,
            ),
            _ => ("Ready", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{test_app, test_thread_with_items};

    #[test]
    fn idle_recovery_status_matches_the_resumed_thread_only() {
        let mut app = test_app();
        let lifecycle = TurnLifecycleSnapshot {
            records: vec![TurnLifecycleRecord::new(
                "a".into(),
                "turn".into(),
                TurnLifecycleState::RecoveryNeeded,
                TurnCleanupState::Unknown,
                None,
                time::OffsetDateTime::UNIX_EPOCH,
            )],
            ..Default::default()
        };
        app.working_status
            .resume(&test_thread_with_items("b", vec![]), &lifecycle);
        assert_eq!(app.native_status(None), ("Ready", false));
        app.working_status
            .resume(&test_thread_with_items("a", vec![]), &lifecycle);
        assert_eq!(app.native_status(None), ("Recovery needed", false));
    }
}
