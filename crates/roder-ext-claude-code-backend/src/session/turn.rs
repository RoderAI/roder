use std::collections::{HashSet, VecDeque};

use roder_api::backend::{
    BackendEvent, BackendHistoryItem, BackendHistoryTurn, BackendTerminalFrame,
};
use serde_json::Value;
use std::time::Duration;
use tokio::time::Instant;

use super::{Composer, Event, now};

pub(super) struct ActiveTurn {
    pub history: BackendHistoryTurn,
    pub pending_prompt: Option<String>,
    pub started: Instant,
    submitted: Option<Instant>,
    saw_busy: bool,
    settled: Option<Instant>,
    stop: Option<String>,
    streamed: HashSet<(String, usize)>,
    previous_lines: HashSet<String>,
}

impl ActiveTurn {
    pub fn new(id: String, text: String) -> Self {
        Self {
            history: BackendHistoryTurn {
                items: vec![BackendHistoryItem::User {
                    id: format!("{id}-user"),
                    text: text.clone(),
                }],
                id,
                status: "inProgress".into(),
                started_at: Some(now()),
                completed_at: None,
            },
            pending_prompt: Some(text),
            started: Instant::now(),
            submitted: None,
            saw_busy: false,
            settled: None,
            stop: None,
            streamed: HashSet::new(),
            previous_lines: HashSet::new(),
        }
    }

    pub fn admitted(&mut self, frame: &BackendTerminalFrame) {
        self.pending_prompt = None;
        self.submitted = Some(Instant::now());
        self.previous_lines = frame.lines.iter().cloned().collect();
    }

    pub fn start_tool(
        &mut self,
        queue: &mut VecDeque<BackendEvent>,
        id: String,
        label: String,
        input: Value,
    ) {
        if self.history.items.iter().any(
            |item| matches!(item, BackendHistoryItem::Tool { id: existing, .. } if existing == &id),
        ) {
            return;
        }
        let input = (!input.is_null()).then_some(input);
        self.history.items.push(BackendHistoryItem::Tool {
            id: id.clone(),
            name: label.clone(),
            input: input.clone(),
            output: None,
            status: "inProgress".into(),
        });
        queue.push_back(BackendEvent::ToolStarted { id, label, input });
    }

    fn finish_tool(
        &mut self,
        queue: &mut VecDeque<BackendEvent>,
        id: String,
        label: String,
        summary: String,
        is_error: bool,
    ) {
        self.start_tool(queue, id.clone(), label.clone(), Value::Null);
        if let Some(BackendHistoryItem::Tool { output, status, .. }) =
            self.history.items.iter_mut().find(|item| matches!(item, BackendHistoryItem::Tool { id: existing, .. } if existing == &id))
        {
            *output = Some(summary.clone());
            *status = if is_error { "failed" } else { "completed" }.into();
        }
        queue.push_back(BackendEvent::ToolFinished {
            id,
            label,
            summary,
            is_error,
        });
    }

    fn text(&mut self, queue: &mut VecDeque<BackendEvent>, delta: String) {
        if delta.is_empty() {
            return;
        }
        if let Some(BackendHistoryItem::Agent { text, .. }) = self
            .history
            .items
            .iter_mut()
            .find(|item| matches!(item, BackendHistoryItem::Agent { .. }))
        {
            text.push_str(&delta);
        } else {
            self.history.items.push(BackendHistoryItem::Agent {
                id: format!("{}-agent-final_answer", self.history.id),
                text: delta.clone(),
            });
        }
        queue.push_back(BackendEvent::Text(delta));
    }

    pub fn observe(&mut self, event: Event, queue: &mut VecDeque<BackendEvent>) {
        match event {
            Event::MessageDisplay {
                message_id,
                index,
                mut delta,
            } => {
                if index == 0
                    && self.streamed.iter().any(|(id, _)| id != &message_id)
                    && !delta.is_empty()
                {
                    delta.insert_str(0, "\n\n");
                }
                if self.streamed.insert((message_id, index)) {
                    self.text(queue, delta);
                }
            }
            Event::PreToolUse {
                tool_name,
                tool_use_id,
                tool_input,
            } => {
                self.start_tool(queue, tool_use_id, tool_name, tool_input);
            }
            Event::PostToolUse {
                tool_name,
                tool_use_id,
                tool_response,
            } => {
                self.finish_tool(
                    queue,
                    tool_use_id,
                    tool_name,
                    tool_text(&tool_response),
                    false,
                );
            }
            Event::PostToolUseFailure {
                tool_name,
                tool_use_id,
                error,
            } => {
                self.finish_tool(queue, tool_use_id, tool_name, error, true);
            }
            Event::Stop {
                last_assistant_message,
            } => {
                if let Some(text) = last_assistant_message
                    && !self.history.items.iter().any(|item| matches!(item, BackendHistoryItem::Agent { text, .. } if !text.is_empty()))
                {
                    self.text(queue, text);
                }
                self.stop = Some("completed".into());
            }
            Event::StopFailure {
                error,
                last_assistant_message,
            } => {
                self.stop = Some(
                    last_assistant_message
                        .or(error)
                        .unwrap_or_else(|| "Claude Code reported an API failure".into()),
                );
            }
            Event::PermissionRequest { .. } => {}
        }
    }

    pub fn check_completion(
        &mut self,
        frame: &BackendTerminalFrame,
        composer: &Composer,
        queue: &mut VecDeque<BackendEvent>,
    ) -> Option<String> {
        self.saw_busy |= composer.busy;
        if !composer.ready {
            self.settled = None;
            return None;
        }
        if let Some(status) = self.stop.take() {
            return Some(status);
        }
        if self.saw_busy
            && self.settled.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(650)
        {
            if !self
                .history
                .items
                .iter()
                .any(|item| matches!(item, BackendHistoryItem::Agent { .. }))
            {
                let reply = frame
                    .lines
                    .iter()
                    .filter(|line| !self.previous_lines.contains(*line))
                    .find_map(|line| {
                        line.trim_start()
                            .strip_prefix("● ")
                            .or_else(|| line.trim_start().strip_prefix("⏺ "))
                    });
                if let Some(reply) = reply {
                    self.text(queue, reply.into());
                } else {
                    return Some("Claude Code returned without an observable response".into());
                }
            }
            return Some("completed".into());
        }
        if self
            .submitted
            .is_some_and(|at| at.elapsed() > Duration::from_secs(25))
            && !self.saw_busy
        {
            return Some("Claude Code did not confirm the submitted prompt".into());
        }
        None
    }

    pub fn close(&mut self, status: &str) {
        self.history.completed_at = Some(now());
        self.history.status = match status {
            "completed" | "interrupted" => status.into(),
            _ => "failed".into(),
        };
        for item in &mut self.history.items {
            if let BackendHistoryItem::Tool { status, .. } = item
                && status == "inProgress"
            {
                *status = "interrupted".into();
            }
        }
    }
}

pub(super) fn tool_text(value: &Value) -> String {
    let text = value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string());
    const LIMIT: usize = 32 * 1024;
    if text.len() <= LIMIT {
        text
    } else {
        format!("{}…", &text[..text.floor_char_boundary(LIMIT)])
    }
}
