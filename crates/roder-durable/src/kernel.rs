use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use anyhow::{Result, bail, ensure};
use roder_api::inference::{
    InferenceEvent, TokenUsage, ToolCallCompleted, finish_reason_from_stop_reason,
};
use roder_api::transcript::{AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Inference(Vec<InferenceEvent>),
    Tool {
        id: String,
        result: String,
        is_error: bool,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub round: u32,
    pub pending: VecDeque<ToolCallCompleted>,
    pub outcome: Option<Outcome>,
    pub(crate) allowed: Arc<HashSet<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Completed { text: String, reason: String },
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Delta {
    pub items: Vec<TranscriptItem>,
    pub usage: Option<TokenUsage>,
    record_calls: bool,
    final_phase: Option<String>,
}

impl Delta {
    // Duplicate fields required by the replay format are persistence overhead.
    pub(crate) fn materialize(&mut self, state: &State) {
        if self.record_calls {
            self.items.extend(state.pending.iter().map(|call| {
                TranscriptItem::ToolCall(ToolCallRecord {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                })
            }));
        }
        if let Some(Outcome::Completed { text, .. }) = &state.outcome
            && !text.is_empty()
        {
            self.items
                .push(TranscriptItem::AssistantMessage(AssistantMessage {
                    text: text.clone(),
                    phase: self.final_phase.take(),
                }));
        }
    }
}

impl State {
    pub(crate) fn advance(&mut self, event: Event) -> Result<Delta> {
        ensure!(self.outcome.is_none(), "turn already closed");
        let mut delta = Delta::default();
        match event {
            Event::Failed(message) => {
                self.pending.clear();
                self.outcome = Some(Outcome::Failed(message));
            }
            Event::Tool {
                id,
                result,
                is_error,
            } => {
                let call = self
                    .pending
                    .pop_front()
                    .ok_or_else(|| anyhow::anyhow!("not expecting a tool"))?;
                ensure!(call.id == id, "wrong tool result");
                delta
                    .items
                    .push(TranscriptItem::ToolResult(ToolResultRecord {
                        id,
                        name: Some(call.name),
                        result,
                        is_error,
                        display_payload: None,
                    }));
            }
            Event::Inference(mut events) => {
                ensure!(self.pending.is_empty(), "tool result required");
                let end = events.pop();
                let mut text = String::new();
                let mut phase = None;
                let mut output = Vec::new();
                let mut output_ids = HashSet::new();
                let mut has_final_output = false;
                for event in events {
                    match event {
                        InferenceEvent::MessageDelta(d) => {
                            if text.is_empty() {
                                text = d.text;
                            } else {
                                text.push_str(&d.text);
                            }
                            phase = d.phase.or(phase);
                        }
                        InferenceEvent::Usage(u) => delta.usage = Some(u),
                        InferenceEvent::OutputItemCompleted(item) => {
                            if let Some(id) = item["id"].as_str()
                                && !output_ids.insert(id.to_owned())
                            {
                                continue;
                            }
                            output.push(item);
                        }
                        InferenceEvent::ProviderMetadata(v) => {
                            has_final_output |= v["output"]
                                .as_array()
                                .is_some_and(|items| !items.is_empty());
                            delta.items.push(TranscriptItem::ProviderMetadata(v))
                        }
                        InferenceEvent::ToolCallCompleted(call) => {
                            ensure!(self.allowed.contains(&call.name), "tool not offered");
                            ensure!(
                                !call.id.is_empty()
                                    && self.pending.len() < 32
                                    && self.pending.iter().all(|c| c.id != call.id),
                                "invalid tool batch"
                            );
                            self.pending.push_back(call);
                        }
                        InferenceEvent::ReasoningDelta(_)
                        | InferenceEvent::ToolCallStarted(_)
                        | InferenceEvent::ToolCallDelta(_) => {}
                        _ => bail!("unsupported event or early terminal event"),
                    }
                }
                self.round += 1;
                let reason = match end {
                    Some(InferenceEvent::Completed(end)) => {
                        finish_reason_from_stop_reason(end.stop_reason.as_deref().unwrap_or("stop"))
                    }
                    Some(InferenceEvent::Failed(e)) => {
                        self.pending.clear();
                        delta.items.clear();
                        self.outcome = Some(Outcome::Failed(e.message));
                        return Ok(delta);
                    }
                    _ => bail!("missing terminal inference event"),
                };
                // Responses providers may report both per-item and final output.
                // Replay only one copy; a raw item alone never authorizes a tool.
                if !output.is_empty() && !has_final_output {
                    delta.items.push(TranscriptItem::ProviderMetadata(
                        serde_json::json!({"output":output}),
                    ));
                }
                if text.is_empty() {
                    for item in delta
                        .items
                        .iter()
                        .filter_map(|item| match item {
                            TranscriptItem::ProviderMetadata(v) => v["output"].as_array(),
                            _ => None,
                        })
                        .flatten()
                    {
                        if item["type"] == "message"
                            && item["role"] == "assistant"
                            && let Some(content) = item["content"].as_array()
                        {
                            for block in content {
                                if block["type"] == "output_text"
                                    && let Some(s) = block["text"].as_str()
                                {
                                    text.push_str(s);
                                }
                            }
                        }
                    }
                }
                if self.pending.is_empty() {
                    ensure!(reason != "toolUse", "missing completed tool calls");
                    delta.final_phase = phase;
                    self.outcome = Some(Outcome::Completed { text, reason });
                } else {
                    if !text.is_empty() {
                        delta
                            .items
                            .push(TranscriptItem::AssistantMessage(AssistantMessage {
                                text,
                                phase,
                            }));
                    }
                    if self.round >= 32 {
                        self.pending.clear();
                        self.outcome = Some(Outcome::Failed("round limit".into()));
                        return Ok(delta);
                    }
                    ensure!(
                        matches!(reason.as_str(), "stop" | "toolUse" | "completed"),
                        "incomplete tool round"
                    );
                    delta.record_calls = true;
                }
            }
        }
        Ok(delta)
    }
}
