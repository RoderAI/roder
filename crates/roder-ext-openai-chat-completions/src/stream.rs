use std::collections::BTreeMap;

use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceEvent, MessageDelta, ReasoningDelta,
    TokenUsage, ToolCallCompleted, ToolCallDelta, ToolCallStarted,
};
use roder_api::sse::{SseDecoder, SseFrame};
use roder_api::tool_schema::ToolNameMapper;
use roder_api::transcript::TranscriptItem;
use serde_json::{Value, json};

use crate::dialect::ChatStreamOptions;

#[derive(Debug)]
pub struct ChatStreamState {
    decoder: SseDecoder,
    tool_name_map: ToolNameMapper,
    tool_calls: BTreeMap<u64, PartialChatToolCall>,
    stop_reason: Option<String>,
    provider_response_id: Option<String>,
    usage: Option<TokenUsage>,
    metadata_chunks: Vec<Value>,
    options: ChatStreamOptions,
    estimated_prompt_tokens: u32,
    estimated_completion_tokens: u32,
}

#[derive(Debug, Default)]
struct PartialChatToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    started: bool,
    completed: bool,
}

impl ChatStreamState {
    pub fn new(tool_name_map: ToolNameMapper) -> Self {
        Self::with_options(tool_name_map, ChatStreamOptions::default(), 0)
    }

    pub fn with_options(
        tool_name_map: ToolNameMapper,
        options: ChatStreamOptions,
        estimated_prompt_tokens: u32,
    ) -> Self {
        Self {
            decoder: SseDecoder::new(),
            tool_name_map,
            tool_calls: BTreeMap::new(),
            stop_reason: None,
            provider_response_id: None,
            usage: None,
            metadata_chunks: Vec::new(),
            options,
            estimated_prompt_tokens,
            estimated_completion_tokens: 0,
        }
    }

    pub fn push_chunk(&mut self, chunk: &[u8]) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut events = Vec::new();
        for frame in self.decoder.push(chunk) {
            events.extend(self.push_sse_frame(&frame)?);
        }
        Ok(events)
    }

    pub fn push_sse_frame(&mut self, frame: &SseFrame) -> anyhow::Result<Vec<InferenceEvent>> {
        if frame.is_done() {
            return Ok(Vec::new());
        }
        self.push_sse_data(frame.data.trim())
    }

    pub fn push_sse_data(&mut self, data: &str) -> anyhow::Result<Vec<InferenceEvent>> {
        if data.is_empty() || data == "[DONE]" {
            return Ok(Vec::new());
        }

        let value: Value = serde_json::from_str(data)?;
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            self.provider_response_id = Some(id.to_string());
        }
        if let Some(usage) = extract_chat_usage(&value) {
            self.usage = Some(usage);
        }
        self.metadata_chunks.push(value.clone());

        let Some(choice) = value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        else {
            return Ok(Vec::new());
        };

        let mut events = Vec::new();
        if let Some(delta) = choice.get("delta") {
            self.handle_delta(delta, &mut events);
        }

        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str)
            && !reason.is_empty()
        {
            self.stop_reason = Some(reason.to_string());
            self.flush_completed_tool_calls(&mut events);
        }

        Ok(events)
    }

    fn handle_delta(&mut self, delta: &Value, events: &mut Vec<InferenceEvent>) {
        if let Some(reasoning) = first_string(delta, &["reasoning_content", "reasoning"])
            && self.should_emit_text(reasoning)
        {
            self.add_estimated_tokens(reasoning);
            events.push(InferenceEvent::ReasoningDelta(ReasoningDelta {
                text: reasoning.to_string(),
            }));
        }
        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && self.should_emit_text(content)
        {
            self.add_estimated_tokens(content);
            events.push(InferenceEvent::MessageDelta(MessageDelta {
                text: content.to_string(),
                phase: None,
            }));
        }
        let mut estimated_arg_tokens = 0u32;
        for tool_call in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0);
            let partial = self.tool_calls.entry(index).or_default();
            if partial.completed {
                continue;
            }
            if let Some(id) = tool_call.get("id").and_then(Value::as_str)
                && !id.is_empty()
            {
                partial.id = Some(id.to_string());
            }
            let mut new_args: Option<&str> = None;
            if let Some(function) = tool_call.get("function") {
                if let Some(name) = function.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    partial.name = Some(name.to_string());
                }
                if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                    if !arguments.is_empty() {
                        new_args = Some(arguments);
                    }
                    partial.arguments.push_str(arguments);
                }
            }

            if !partial.started {
                if let (Some(id), Some(raw_name)) = (partial.id.as_ref(), partial.name.as_ref()) {
                    partial.started = true;
                    let canonical = self.tool_name_map.canonical_name(raw_name).to_string();
                    events.push(InferenceEvent::ToolCallStarted(ToolCallStarted {
                        id: id.clone(),
                        name: canonical,
                    }));
                    if !partial.arguments.is_empty() {
                        let initial = partial.arguments.clone();
                        estimated_arg_tokens = estimated_arg_tokens
                            .saturating_add(estimate_tokens_from_chars(initial.len()));
                        events.push(InferenceEvent::ToolCallDelta(ToolCallDelta {
                            id: id.clone(),
                            arguments_delta: initial,
                        }));
                    }
                }
            } else if let (Some(id), Some(arguments)) = (partial.id.as_ref(), new_args) {
                estimated_arg_tokens = estimated_arg_tokens
                    .saturating_add(estimate_tokens_from_chars(arguments.len()));
                events.push(InferenceEvent::ToolCallDelta(ToolCallDelta {
                    id: id.clone(),
                    arguments_delta: arguments.to_string(),
                }));
            }
        }
        if self.options.fallback_usage_estimate {
            self.estimated_completion_tokens = self
                .estimated_completion_tokens
                .saturating_add(estimated_arg_tokens);
        }
    }

    fn flush_completed_tool_calls(&mut self, events: &mut Vec<InferenceEvent>) {
        for call in self.tool_calls.values_mut() {
            if call.completed {
                continue;
            }
            let (Some(id), Some(raw_name)) = (call.id.as_ref(), call.name.as_ref()) else {
                continue;
            };
            let canonical = self.tool_name_map.canonical_name(raw_name).to_string();
            if !call.started {
                call.started = true;
                events.push(InferenceEvent::ToolCallStarted(ToolCallStarted {
                    id: id.clone(),
                    name: canonical.clone(),
                }));
                if !call.arguments.is_empty() {
                    events.push(InferenceEvent::ToolCallDelta(ToolCallDelta {
                        id: id.clone(),
                        arguments_delta: call.arguments.clone(),
                    }));
                }
            }
            call.completed = true;
            events.push(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: id.clone(),
                name: canonical,
                arguments: call.arguments.clone(),
            }));
        }
    }

    pub fn finish(mut self) -> Vec<InferenceEvent> {
        let mut events = Vec::new();
        if let Some(frame) = self.decoder.finish()
            && let Ok(trailing) = self.push_sse_frame(&frame)
        {
            events.extend(trailing);
        }
        self.flush_completed_tool_calls(&mut events);
        if let Some(usage) = self.usage {
            events.push(InferenceEvent::Usage(usage));
        } else if self.options.fallback_usage_estimate {
            let completion = self.estimated_completion_tokens.max(1);
            events.push(InferenceEvent::Usage(TokenUsage::new(
                self.estimated_prompt_tokens,
                completion,
                self.estimated_prompt_tokens.saturating_add(completion),
            )));
        }
        events.push(InferenceEvent::ProviderMetadata(json!({
            "chunks": self.metadata_chunks,
        })));
        events.push(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: self.stop_reason,
            provider_response_id: self.provider_response_id,
        }));
        events
    }

    fn should_emit_text(&self, text: &str) -> bool {
        if self.options.skip_whitespace_only_deltas {
            !text.trim().is_empty()
        } else {
            !text.is_empty()
        }
    }

    fn add_estimated_tokens(&mut self, text: &str) {
        if self.options.fallback_usage_estimate {
            self.estimated_completion_tokens = self
                .estimated_completion_tokens
                .saturating_add(estimate_tokens_from_chars(text.len()));
        }
    }
}

pub(crate) fn estimate_prompt_tokens(request: &AgentInferenceRequest, tools: &[Value]) -> u32 {
    let mut chars = request
        .instructions
        .system
        .as_deref()
        .unwrap_or_default()
        .len()
        + request
            .instructions
            .developer
            .as_deref()
            .unwrap_or_default()
            .len()
        + request
            .instructions
            .developer_context
            .as_deref()
            .unwrap_or_default()
            .len();
    for item in &request.transcript {
        chars = chars.saturating_add(match item {
            TranscriptItem::UserMessage(m) => m.text.len(),
            TranscriptItem::AssistantMessage(m) => m.text.len(),
            TranscriptItem::ToolCall(c) => c.name.len().saturating_add(c.arguments.len()),
            TranscriptItem::ToolResult(r) => r.result.len(),
            TranscriptItem::ContextCompaction(c) => c.summary.len(),
            TranscriptItem::ReasoningSummary(s) => s.text.len(),
            TranscriptItem::FileChange(_)
            | TranscriptItem::Error(_)
            | TranscriptItem::ProviderMetadata(_) => 0,
        });
    }
    chars = chars.saturating_add(tools.iter().map(|t| t.to_string().len()).sum::<usize>());
    estimate_tokens_from_chars(chars).max(1)
}

fn estimate_tokens_from_chars(chars: usize) -> u32 {
    u32::try_from(chars.saturating_add(3) / 4).unwrap_or(u32::MAX)
}

pub(crate) fn extract_chat_usage(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage")?;
    let prompt_tokens = first_u32(
        usage,
        &[
            "prompt_tokens",
            "input_tokens",
            "promptTokens",
            "inputTokens",
        ],
    );
    let completion_tokens = first_u32(
        usage,
        &[
            "completion_tokens",
            "output_tokens",
            "completionTokens",
            "outputTokens",
        ],
    );
    let total_tokens = first_u32(usage, &["total_tokens", "totalTokens"]);
    if prompt_tokens.is_none() && completion_tokens.is_none() && total_tokens.is_none() {
        return None;
    }
    let prompt_tokens = prompt_tokens.unwrap_or_default();
    let completion_tokens = completion_tokens.unwrap_or_default();
    let cached_prompt_tokens = pointer_u32(usage, "/prompt_tokens_details/cached_tokens")
        .or_else(|| pointer_u32(usage, "/input_tokens_details/cached_tokens"))
        .unwrap_or_default();
    Some(
        TokenUsage::new(
            prompt_tokens,
            completion_tokens,
            total_tokens.unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens)),
        )
        .with_cached_prompt_tokens(cached_prompt_tokens),
    )
}

fn first_u32(value: &Value, keys: &[&str]) -> Option<u32> {
    keys.iter().find_map(|key| number_to_u32(value.get(*key)))
}

fn pointer_u32(value: &Value, pointer: &str) -> Option<u32> {
    number_to_u32(value.pointer(pointer))
}

fn number_to_u32(value: Option<&Value>) -> Option<u32> {
    value?.as_u64().and_then(|n| u32::try_from(n).ok())
}

fn first_string<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
}
