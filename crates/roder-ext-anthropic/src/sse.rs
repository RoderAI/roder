use std::collections::BTreeMap;

use roder_api::inference::{
    CompletionMetadata, HostedToolCallCompleted, HostedToolCallStarted, InferenceEvent,
    InferenceFailure, MessageDelta, ReasoningDelta, ToolCallCompleted, ToolCallDelta,
    ToolCallStarted,
};
use roder_api::sse::{SseDecoder, SseFrame};
use roder_api::tools::ToolSpec;
use serde_json::{Value, json};

use crate::request::{canonical_tool_name, parse_json_object};
use crate::usage::extract_usage;

enum ContentBlock {
    Text {
        text: String,
        citations: Vec<Value>,
    },
    Thinking {
        thinking: String,
        signature: String,
    },
    ToolUse {
        id: String,
        wire_name: String,
        partial_json: String,
    },
    /**
     * Anthropic `server_tool_use` tool-search blocks map to the canonical
     * hosted tool-call lifecycle so provider-native tool search stays visible
     * in the same timeline as other hosted tools, while the block value is
     * still accumulated for ProviderMetadata reconstruction.
     */
    ToolSearchUse {
        id: String,
        value: Value,
        partial_json: String,
    },
    /**
     * Remaining provider-native blocks (e.g. other server_tool_use kinds and
     * tool_search_tool_result) emit no inference events, but their streamed
     * input is still accumulated so the reconstructed ProviderMetadata
     * matches the non-streaming response.
     */
    Other {
        value: Value,
        partial_json: String,
    },
}

/**
 * Incrementally maps Anthropic Messages SSE frames to inference events while
 * reconstructing the final message value (content, stop_reason, usage) so the
 * terminal ProviderMetadata event matches the non-streaming response shape.
 */
pub struct AnthropicStreamState {
    tools: Vec<ToolSpec>,
    blocks: BTreeMap<u64, ContentBlock>,
    message: Value,
    usage: Option<Value>,
    stop_reason: Option<String>,
    pub terminal: bool,
}

impl AnthropicStreamState {
    pub fn new(tools: Vec<ToolSpec>) -> Self {
        Self {
            tools,
            blocks: BTreeMap::new(),
            message: json!({}),
            usage: None,
            stop_reason: None,
            terminal: false,
        }
    }

    pub fn is_terminal(&self) -> bool {
        self.terminal
    }

    /// Parses one decoded [`SseFrame`] into canonical inference events.
    pub fn push_sse_frame(&mut self, frame: &SseFrame) -> anyhow::Result<Vec<InferenceEvent>> {
        if frame.data.is_empty() || frame.is_done() {
            return Ok(Vec::new());
        }
        self.push_event_data(frame.event.as_deref(), &frame.data)
    }

    /// Convenience helper for raw single-frame strings in tests and callers.
    pub fn push_frame(&mut self, frame: &str) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut decoder = SseDecoder::new();
        let mut events = Vec::new();
        for parsed in decoder.push(frame.as_bytes()) {
            events.extend(self.push_sse_frame(&parsed)?);
        }
        if let Some(parsed) = decoder.finish() {
            events.extend(self.push_sse_frame(&parsed)?);
        }
        Ok(events)
    }

    /// Parses one decoded SSE event payload (`event:` name + joined `data:` text).
    pub fn push_event_data(
        &mut self,
        event_name: Option<&str>,
        data_json: &str,
    ) -> anyhow::Result<Vec<InferenceEvent>> {
        let data: Value = serde_json::from_str(data_json)
            .map_err(|err| anyhow::anyhow!("failed to parse Anthropic SSE data as JSON: {err}"))?;
        let kind = data
            .get("type")
            .and_then(Value::as_str)
            .or(event_name)
            .unwrap_or_default()
            .to_string();
        Ok(self.apply(&kind, &data))
    }

    pub fn apply(&mut self, kind: &str, data: &Value) -> Vec<InferenceEvent> {
        match kind {
            "message_start" => {
                if let Some(message) = data.get("message").filter(|value| value.is_object()) {
                    self.message = message.clone();
                }
                if let Some(usage) = self.message.get("usage") {
                    merge_usage(&mut self.usage, usage);
                }
                self.message["content"] = json!([]);
                Vec::new()
            }
            "content_block_start" => self.start_block(data),
            "content_block_delta" => self.apply_delta(data),
            "content_block_stop" => self.stop_block(data),
            "message_delta" => {
                if let Some(delta) = data.get("delta").and_then(Value::as_object) {
                    for (key, value) in delta {
                        self.message[key] = value.clone();
                    }
                    if let Some(stop_reason) = delta.get("stop_reason").and_then(Value::as_str) {
                        self.stop_reason = Some(stop_reason.to_string());
                    }
                }
                if let Some(usage) = data.get("usage") {
                    merge_usage(&mut self.usage, usage);
                }
                Vec::new()
            }
            "message_stop" => self.finish(),
            // Provider-signaled errors (e.g. overloaded_error on an HTTP 200
            // connection) end the turn as a terminal Failed event, mirroring
            // the openai-responses provider; the stream itself stays Ok so
            // the host records exactly one turn failure.
            "error" => {
                let error_type = data
                    .pointer("/error/type")
                    .and_then(Value::as_str)
                    .unwrap_or("api_error");
                let message = data
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error");
                self.terminal = true;
                vec![InferenceEvent::Failed(InferenceFailure {
                    message: format!("Anthropic stream error ({error_type}): {message}"),
                })]
            }
            // ping and unknown event types are skipped.
            _ => Vec::new(),
        }
    }

    fn start_block(&mut self, data: &Value) -> Vec<InferenceEvent> {
        let index = data.get("index").and_then(Value::as_u64).unwrap_or(0);
        let block = data
            .get("content_block")
            .cloned()
            .unwrap_or_else(|| json!({}));
        match block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text" => {
                let text = str_field(&block, "text");
                let events = (!text.is_empty())
                    .then(|| {
                        InferenceEvent::MessageDelta(MessageDelta {
                            text: text.clone(),
                            phase: None,
                        })
                    })
                    .into_iter()
                    .collect();
                self.blocks.insert(
                    index,
                    ContentBlock::Text {
                        text,
                        citations: Vec::new(),
                    },
                );
                events
            }
            "thinking" => {
                let thinking = str_field(&block, "thinking");
                let events = (!thinking.is_empty())
                    .then(|| {
                        InferenceEvent::ReasoningDelta(ReasoningDelta {
                            text: thinking.clone(),
                        })
                    })
                    .into_iter()
                    .collect();
                self.blocks.insert(
                    index,
                    ContentBlock::Thinking {
                        thinking,
                        signature: String::new(),
                    },
                );
                events
            }
            "tool_use" => {
                let id = str_field(&block, "id");
                let wire_name = str_field(&block, "name");
                let name = canonical_tool_name(&wire_name, &self.tools);
                self.blocks.insert(
                    index,
                    ContentBlock::ToolUse {
                        id: id.clone(),
                        wire_name,
                        partial_json: String::new(),
                    },
                );
                vec![InferenceEvent::ToolCallStarted(ToolCallStarted {
                    id,
                    name,
                })]
            }
            "server_tool_use"
                if block.get("name").and_then(Value::as_str) == Some("tool_search") =>
            {
                let id = str_field(&block, "id");
                self.blocks.insert(
                    index,
                    ContentBlock::ToolSearchUse {
                        id: id.clone(),
                        value: block,
                        partial_json: String::new(),
                    },
                );
                vec![InferenceEvent::HostedToolCallStarted(
                    HostedToolCallStarted {
                        id,
                        name: "tool_search".to_string(),
                    },
                )]
            }
            _ => {
                self.blocks.insert(
                    index,
                    ContentBlock::Other {
                        value: block,
                        partial_json: String::new(),
                    },
                );
                Vec::new()
            }
        }
    }

    fn apply_delta(&mut self, data: &Value) -> Vec<InferenceEvent> {
        let index = data.get("index").and_then(Value::as_u64).unwrap_or(0);
        let Some(delta) = data.get("delta") else {
            return Vec::new();
        };
        let delta_type = delta
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(block) = self.blocks.get_mut(&index) else {
            return Vec::new();
        };
        match (delta_type, block) {
            ("text_delta", ContentBlock::Text { text, .. }) => {
                let Some(chunk) = delta.get("text").and_then(Value::as_str) else {
                    return Vec::new();
                };
                if chunk.is_empty() {
                    return Vec::new();
                }
                text.push_str(chunk);
                vec![InferenceEvent::MessageDelta(MessageDelta {
                    text: chunk.to_string(),
                    phase: None,
                })]
            }
            ("thinking_delta", ContentBlock::Thinking { thinking, .. }) => {
                let Some(chunk) = delta.get("thinking").and_then(Value::as_str) else {
                    return Vec::new();
                };
                if chunk.is_empty() {
                    return Vec::new();
                }
                thinking.push_str(chunk);
                vec![InferenceEvent::ReasoningDelta(ReasoningDelta {
                    text: chunk.to_string(),
                })]
            }
            ("signature_delta", ContentBlock::Thinking { signature, .. }) => {
                if let Some(chunk) = delta.get("signature").and_then(Value::as_str) {
                    signature.push_str(chunk);
                }
                Vec::new()
            }
            (
                "input_json_delta",
                ContentBlock::ToolUse {
                    id, partial_json, ..
                },
            ) => {
                let Some(chunk) = delta.get("partial_json").and_then(Value::as_str) else {
                    return Vec::new();
                };
                if chunk.is_empty() {
                    return Vec::new();
                }
                partial_json.push_str(chunk);
                vec![InferenceEvent::ToolCallDelta(ToolCallDelta {
                    id: id.clone(),
                    arguments_delta: chunk.to_string(),
                })]
            }
            (
                "input_json_delta",
                ContentBlock::ToolSearchUse { partial_json, .. }
                | ContentBlock::Other { partial_json, .. },
            ) => {
                if let Some(chunk) = delta.get("partial_json").and_then(Value::as_str) {
                    partial_json.push_str(chunk);
                }
                Vec::new()
            }
            ("citations_delta", ContentBlock::Text { citations, .. }) => {
                if let Some(citation) = delta.get("citation") {
                    citations.push(citation.clone());
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn stop_block(&mut self, data: &Value) -> Vec<InferenceEvent> {
        let index = data.get("index").and_then(Value::as_u64).unwrap_or(0);
        self.close_block(index)
    }

    fn close_block(&mut self, index: u64) -> Vec<InferenceEvent> {
        let Some(block) = self.blocks.remove(&index) else {
            return Vec::new();
        };
        let (value, events) = match block {
            ContentBlock::Text { text, citations } => {
                let mut value = json!({ "type": "text", "text": text });
                if !citations.is_empty() {
                    value["citations"] = json!(citations);
                }
                (value, Vec::new())
            }
            ContentBlock::Thinking {
                thinking,
                signature,
            } => (
                json!({ "type": "thinking", "thinking": thinking, "signature": signature }),
                Vec::new(),
            ),
            ContentBlock::ToolUse {
                id,
                wire_name,
                partial_json,
            } => {
                let input = parse_json_object(&partial_json);
                let call = ToolCallCompleted {
                    id: id.clone(),
                    name: canonical_tool_name(&wire_name, &self.tools),
                    arguments: input.to_string(),
                };
                (
                    json!({ "type": "tool_use", "id": id, "name": wire_name, "input": input }),
                    vec![InferenceEvent::ToolCallCompleted(call)],
                )
            }
            ContentBlock::ToolSearchUse {
                id,
                mut value,
                partial_json,
            } => {
                let input = if partial_json.is_empty() {
                    value.get("input").cloned().unwrap_or_else(|| json!({}))
                } else {
                    parse_json_object(&partial_json)
                };
                value["input"] = input.clone();
                let call = HostedToolCallCompleted {
                    id,
                    name: "tool_search".to_string(),
                    arguments: input.to_string(),
                };
                (value, vec![InferenceEvent::HostedToolCallCompleted(call)])
            }
            ContentBlock::Other {
                mut value,
                partial_json,
            } => {
                if !partial_json.is_empty() {
                    value["input"] = parse_json_object(&partial_json);
                }
                (value, Vec::new())
            }
        };
        match self
            .message
            .get_mut("content")
            .and_then(Value::as_array_mut)
        {
            Some(content) => content.push(value),
            None => self.message["content"] = json!([value]),
        }
        events
    }

    fn finish(&mut self) -> Vec<InferenceEvent> {
        if self.terminal {
            return Vec::new();
        }
        self.terminal = true;
        let mut events = Vec::new();
        // message_stop with still-open blocks is a protocol violation; flush
        // them (in index order) so accumulated text is not silently dropped
        // and started tool calls still complete.
        let open_blocks: Vec<u64> = self.blocks.keys().copied().collect();
        for index in open_blocks {
            events.extend(self.close_block(index));
        }
        if let Some(usage_value) = &self.usage {
            self.message["usage"] = usage_value.clone();
            if let Some(usage) = extract_usage(&self.message) {
                events.push(InferenceEvent::Usage(usage));
            }
        }
        events.push(InferenceEvent::ProviderMetadata(self.message.clone()));
        events.push(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: self.stop_reason.clone(),
            provider_response_id: self
                .message
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string),
        }));
        events
    }
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Skips null fields so a partial `message_delta` usage (e.g. only
/// `output_tokens`) never clears input/cache counts captured at
/// `message_start`.
fn merge_usage(target: &mut Option<Value>, incoming: &Value) {
    let Some(incoming) = incoming.as_object() else {
        return;
    };
    let target = target.get_or_insert_with(|| json!({}));
    for (key, value) in incoming {
        if !value.is_null() {
            target[key.as_str()] = value.clone();
        }
    }
}

#[cfg(test)]
#[path = "sse_tool_search_tests.rs"]
mod sse_tool_search_tests;

#[cfg(test)]
#[path = "sse_tests.rs"]
mod tests;
