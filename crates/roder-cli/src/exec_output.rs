use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Context;
use roder_protocol::{
    Item, JsonRpcNotification, ThreadItemDelta, ThreadItemEvent, ThreadItemEventKind,
    TurnCompletedNotification, TurnStartedNotification,
};

use crate::exec::{OutputState, OutputWriter, print_diagnostic};
use crate::exec_events::{ExecEvent, ExecItem, ExecUsage};

pub(crate) struct ExecOutput {
    json: bool,
    output_last_message: Option<PathBuf>,
    writer: OutputWriter,
    message_items: HashMap<String, String>,
    emitted_completed: bool,
    final_message: Option<String>,
    #[cfg(test)]
    captured_events: Vec<ExecEvent>,
}

impl ExecOutput {
    pub(crate) fn new(json: bool, output_last_message: Option<PathBuf>) -> Self {
        Self {
            json,
            output_last_message,
            writer: OutputWriter::stdout(),
            message_items: HashMap::new(),
            emitted_completed: false,
            final_message: None,
            #[cfg(test)]
            captured_events: Vec::new(),
        }
    }

    pub(crate) fn emit_event(&mut self, event: ExecEvent) -> anyhow::Result<()> {
        if self.json {
            self.writer
                .write(format!("{}\n", serde_json::to_string(&event)?));
        }
        #[cfg(test)]
        self.captured_events.push(event);
        Ok(())
    }

    pub(crate) fn emit_error(&mut self, message: impl Into<String>) -> anyhow::Result<()> {
        let message = message.into();
        if self.json {
            self.emit_event(ExecEvent::Error { message })
        } else {
            print_diagnostic(message);
            Ok(())
        }
    }

    pub(crate) fn process_notification(
        &mut self,
        notification: &JsonRpcNotification,
        thread_id: &str,
        turn_id: &str,
    ) -> anyhow::Result<Option<TurnTerminalState>> {
        match notification.method.as_str() {
            "turn/started" => {
                let params: TurnStartedNotification =
                    serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id && params.turn.id == turn_id {
                    self.emit_event(ExecEvent::TurnStarted {
                        turn_id: params.turn.id,
                    })?;
                }
            }
            "item/started" => {
                let params: ThreadItemEvent = serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id
                    && params.turn_id == turn_id
                    && let ThreadItemEventKind::ItemStarted { item } = params.event
                {
                    if let Item::AgentMessage {
                        id, text, phase, ..
                    } = &item
                    {
                        if text.is_empty() {
                            self.message_items.remove(id);
                        } else {
                            self.message_items.insert(id.clone(), text.clone());
                            if phase.as_deref() != Some("reasoning") {
                                self.final_message = Some(text.clone());
                            }
                        }
                    }
                    self.emit_event(ExecEvent::ItemStarted { item: item.into() })?;
                }
            }
            "item/completed" => {
                let params: ThreadItemEvent = serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id
                    && params.turn_id == turn_id
                    && let ThreadItemEventKind::ItemCompleted { item } = params.event
                {
                    match &item {
                        Item::AgentMessage {
                            id, text, phase, ..
                        } => {
                            self.message_items.remove(id);
                            if phase.as_deref() != Some("reasoning") {
                                self.final_message = Some(text.to_string());
                            }
                        }
                        Item::Reasoning { id, .. } => {
                            self.message_items.remove(id);
                        }
                        _ => {}
                    }
                    self.emit_event(ExecEvent::ItemCompleted { item: item.into() })?;
                }
            }
            "item/agentMessage/delta" => {
                let params: ThreadItemEvent = serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id
                    && params.turn_id == turn_id
                    && let ThreadItemEventKind::ItemDelta { item_id, delta } = params.event
                    && let ThreadItemDelta::AgentMessageText { delta, phase } = delta
                {
                    if phase.as_deref() != Some("reasoning") {
                        let text = self.message_items.entry(item_id.clone()).or_default();
                        text.push_str(&delta);
                        self.final_message = Some(text.clone());
                    }
                    self.emit_event(ExecEvent::ItemUpdated {
                        item: ExecItem {
                            id: item_id,
                            kind: "agentMessage".to_string(),
                            text: None,
                            delta: Some(delta),
                            status: Some("inProgress".to_string()),
                            phase,
                            tool_name: None,
                            tool_call_id: None,
                            payload: None,
                        },
                    })?;
                }
            }
            "item/reasoning/textDelta" => {
                let params: ThreadItemEvent = serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id
                    && params.turn_id == turn_id
                    && let ThreadItemEventKind::ItemDelta { item_id, delta } = params.event
                    && let ThreadItemDelta::ReasoningText { delta, .. } = delta
                {
                    self.emit_event(ExecEvent::ItemUpdated {
                        item: ExecItem {
                            id: item_id,
                            kind: "reasoning".to_string(),
                            text: None,
                            delta: Some(delta),
                            status: Some("inProgress".to_string()),
                            phase: Some("reasoning".to_string()),
                            tool_name: None,
                            tool_call_id: None,
                            payload: None,
                        },
                    })?;
                }
            }
            "turn/completed" => {
                let params: TurnCompletedNotification =
                    serde_json::from_value(notification.params.clone())?;
                if params.thread_id == thread_id && params.turn.id == turn_id {
                    self.emitted_completed = true;
                    let error = params.turn.error.as_ref().map(|value| value.to_string());
                    let status = params.turn.status;
                    if status == "completed" && error.is_none() {
                        self.emit_event(ExecEvent::TurnCompleted {
                            usage: params.turn.usage.into(),
                        })?;
                        return Ok(Some(TurnTerminalState::Completed));
                    }
                    let error = error.unwrap_or(status);
                    self.emit_event(ExecEvent::TurnFailed {
                        error: error.clone(),
                        usage: params.turn.usage.into(),
                    })?;
                    return Ok(Some(TurnTerminalState::Failed(error)));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    pub(crate) fn backfill_final_message(&mut self, items: &[Item]) {
        if let Some(Item::AgentMessage { text, .. }) = items
            .iter()
            .rev()
            .find(|item| matches!(item, Item::AgentMessage { phase, .. } if phase.as_deref() != Some("reasoning")))
        {
            self.final_message = Some(text.clone());
        }
    }

    pub(crate) fn finish(&mut self, terminal: &TurnTerminalState) -> anyhow::Result<()> {
        let final_message = self.final_message.clone().unwrap_or_default();
        if let Some(path) = self.output_last_message.as_deref() {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            std::fs::write(path, &final_message)
                .with_context(|| format!("writing {}", path.display()))?;
        }

        if !self.json && matches!(terminal, TurnTerminalState::Completed) {
            self.writer.write(final_message);
        }

        if self.json && !self.emitted_completed {
            match terminal {
                TurnTerminalState::Completed => self.emit_event(ExecEvent::TurnCompleted {
                    usage: ExecUsage::default(),
                })?,
                TurnTerminalState::Failed(error) | TurnTerminalState::Stopped(error) => self
                    .emit_event(ExecEvent::TurnFailed {
                        error: error.clone(),
                        usage: ExecUsage::default(),
                    })?,
            }
        }
        Ok(())
    }

    /// Resolves, with the reason, once output can no longer be written.
    pub(crate) async fn stopped(&self) -> String {
        self.writer.stopped().await
    }

    pub(crate) async fn drain(&mut self) -> OutputState {
        self.writer.drain().await
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TurnTerminalState {
    Completed,
    Failed(String),
    /// Ended early by a signal or because nothing can read the output.
    Stopped(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_protocol::JsonRpcNotification;

    #[test]
    fn exec_output_tracks_agent_message_delta() {
        let mut output = ExecOutput::new(false, None);
        let notification = JsonRpcNotification {
            jsonrpc: "2.0".to_string(),
            method: "item/agentMessage/delta".to_string(),
            params: serde_json::json!({
                "seq": 1,
                "eventId": "event_1",
                "threadId": "thread_1",
                "turnId": "turn_1",
                "timestamp": "1970-01-01T00:00:00Z",
                "event": {
                    "type": "itemDelta",
                    "itemId": "item_1",
                    "delta": {
                        "type": "agentMessageText",
                        "delta": "hello"
                    }
                }
            }),
        };

        let state = output
            .process_notification(&notification, "thread_1", "turn_1")
            .unwrap();
        assert_eq!(state, None);
        assert_eq!(output.final_message.as_deref(), Some("hello"));
    }

    fn delta_notification(
        method: &str,
        item_id: &str,
        delta_json: serde_json::Value,
    ) -> JsonRpcNotification {
        JsonRpcNotification {
            jsonrpc: "2.0".to_string(),
            method: method.to_string(),
            params: serde_json::json!({
                "seq": 1,
                "eventId": "event_1",
                "threadId": "thread_1",
                "turnId": "turn_1",
                "timestamp": "1970-01-01T00:00:00Z",
                "event": {
                    "type": "itemDelta",
                    "itemId": item_id,
                    "delta": delta_json
                }
            }),
        }
    }

    fn item_lifecycle_notification(
        method: &str,
        event_type: &str,
        item_id: &str,
        text: &str,
        status: &str,
    ) -> JsonRpcNotification {
        JsonRpcNotification {
            jsonrpc: "2.0".to_string(),
            method: method.to_string(),
            params: serde_json::json!({
                "seq": 1,
                "eventId": "event_1",
                "threadId": "thread_1",
                "turnId": "turn_1",
                "timestamp": "1970-01-01T00:00:00Z",
                "event": {
                    "type": event_type,
                    "item": {
                        "type": "agentMessage",
                        "id": item_id,
                        "text": text,
                        "phase": "commentary",
                        "status": status
                    }
                }
            }),
        }
    }

    #[test]
    fn exec_output_emits_incremental_delta_not_quadratic_cumulative_text() {
        let mut output = ExecOutput::new(false, None);
        for chunk in ["alpha ", "beta ", "gamma"] {
            let note = delta_notification(
                "item/agentMessage/delta",
                "turn_1-agent-commentary",
                serde_json::json!({
                    "type": "agentMessageText",
                    "delta": chunk,
                    "phase": "commentary"
                }),
            );
            output
                .process_notification(&note, "thread_1", "turn_1")
                .unwrap();
        }
        let reasoning_note = delta_notification(
            "item/reasoning/textDelta",
            "turn_1-reasoning",
            serde_json::json!({
                "type": "reasoningText",
                "delta": "think",
                "contentIndex": 0
            }),
        );
        output
            .process_notification(&reasoning_note, "thread_1", "turn_1")
            .unwrap();

        assert_eq!(output.final_message.as_deref(), Some("alpha beta gamma"));
        assert!(!output.message_items.contains_key("turn_1-reasoning"));
        let serialized: Vec<serde_json::Value> = output
            .captured_events
            .iter()
            .map(|event| serde_json::to_value(event).unwrap())
            .collect();
        assert_eq!(serialized.len(), 4);
        assert_eq!(serialized[0]["item"]["delta"], "alpha ");
        assert!(serialized[0]["item"].get("text").is_none());
        assert_eq!(serialized[1]["item"]["delta"], "beta ");
        assert!(serialized[1]["item"].get("text").is_none());
        assert_eq!(serialized[2]["item"]["delta"], "gamma");
        assert!(serialized[2]["item"].get("text").is_none());
        assert_eq!(serialized[3]["item"]["type"], "reasoning");
        assert_eq!(serialized[3]["item"]["delta"], "think");
        assert!(serialized[3]["item"].get("text").is_none());
    }

    #[test]
    fn exec_output_resets_message_buffer_across_reused_item_ids() {
        let mut output = ExecOutput::new(false, None);
        let id = "turn_1-agent-commentary";

        for (round_text, chunks) in [
            ("round one", ["round ", "one"]),
            ("round two", ["round ", "two"]),
        ] {
            let started =
                item_lifecycle_notification("item/started", "itemStarted", id, "", "inProgress");
            output
                .process_notification(&started, "thread_1", "turn_1")
                .unwrap();
            for chunk in chunks {
                let delta = delta_notification(
                    "item/agentMessage/delta",
                    id,
                    serde_json::json!({
                        "type": "agentMessageText",
                        "delta": chunk,
                        "phase": "commentary"
                    }),
                );
                output
                    .process_notification(&delta, "thread_1", "turn_1")
                    .unwrap();
            }
            assert_eq!(output.final_message.as_deref(), Some(round_text));
            let completed = item_lifecycle_notification(
                "item/completed",
                "itemCompleted",
                id,
                round_text,
                "completed",
            );
            output
                .process_notification(&completed, "thread_1", "turn_1")
                .unwrap();
            assert!(!output.message_items.contains_key(id));
        }

        assert_eq!(output.final_message.as_deref(), Some("round two"));
    }
}
