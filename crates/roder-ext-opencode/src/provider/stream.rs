use std::collections::BTreeMap;

use roder_api::inference::{
    CompletionMetadata, InferenceEvent, MessageDelta, TokenUsage, ToolCallCompleted,
};
use roder_api::sse::{SseDecoder, SseFrame};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};

#[derive(Debug)]
pub(super) struct ChatStreamState {
    decoder: SseDecoder,
    tool_name_map: ToolNameMapper,
    tool_calls: BTreeMap<u64, PartialChatToolCall>,
    stop_reason: Option<String>,
    provider_response_id: Option<String>,
    usage: Option<TokenUsage>,
    metadata_chunks: Vec<Value>,
}

#[derive(Debug, Default)]
struct PartialChatToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

impl ChatStreamState {
    pub(super) fn new(tool_name_map: ToolNameMapper) -> Self {
        Self {
            decoder: SseDecoder::new(),
            tool_name_map,
            tool_calls: BTreeMap::new(),
            stop_reason: None,
            provider_response_id: None,
            usage: None,
            metadata_chunks: Vec::new(),
        }
    }

    pub(super) fn push_chunk(&mut self, chunk: &[u8]) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut events = Vec::new();
        for frame in self.decoder.push(chunk) {
            events.extend(self.push_sse_frame(&frame)?);
        }
        Ok(events)
    }

    fn push_sse_frame(&mut self, frame: &SseFrame) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut events = Vec::new();
        if frame.data.is_empty() || frame.is_done() {
            return Ok(events);
        }

        let value: Value = serde_json::from_str(&frame.data)?;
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
            return Ok(events);
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop_reason = Some(reason.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            return Ok(events);
        };
        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            events.push(InferenceEvent::MessageDelta(MessageDelta {
                text: content.to_string(),
                phase: None,
            }));
        }
        for tool_call in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0);
            let partial = self.tool_calls.entry(index).or_default();
            if let Some(id) = tool_call.get("id").and_then(Value::as_str) {
                partial.id = Some(id.to_string());
            }
            if let Some(function) = tool_call.get("function") {
                if let Some(name) = function.get("name").and_then(Value::as_str) {
                    partial.name = Some(name.to_string());
                }
                if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                    partial.arguments.push_str(arguments);
                }
            }
        }
        Ok(events)
    }

    pub(super) fn finish(mut self) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut events = Vec::new();
        if let Some(frame) = self.decoder.finish() {
            events.extend(self.push_sse_frame(&frame)?);
        }
        for (_, call) in self.tool_calls {
            let Some(id) = call.id else {
                continue;
            };
            let Some(name) = call.name else {
                continue;
            };
            events.push(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id,
                name: self.tool_name_map.canonical_name(&name).to_string(),
                arguments: call.arguments,
            }));
        }
        if let Some(usage) = self.usage {
            events.push(InferenceEvent::Usage(usage));
        }
        events.push(InferenceEvent::ProviderMetadata(json!({
            "chunks": self.metadata_chunks,
        })));
        events.push(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: self.stop_reason,
            provider_response_id: self.provider_response_id,
        }));
        Ok(events)
    }
}

fn extract_chat_usage(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage")?;
    let cached_prompt_tokens = number_to_u32(usage.pointer("/prompt_tokens_details/cached_tokens"))
        .or_else(|| number_to_u32(usage.pointer("/input_tokens_details/cached_tokens")))
        .unwrap_or_default();
    Some(
        TokenUsage::new(
            number_to_u32(usage.get("prompt_tokens")).unwrap_or_default(),
            number_to_u32(usage.get("completion_tokens")).unwrap_or_default(),
            number_to_u32(usage.get("total_tokens")).unwrap_or_default(),
        )
        .with_cached_prompt_tokens(cached_prompt_tokens),
    )
}

fn number_to_u32(value: Option<&Value>) -> Option<u32> {
    value?.as_u64().and_then(|n| u32::try_from(n).ok())
}
