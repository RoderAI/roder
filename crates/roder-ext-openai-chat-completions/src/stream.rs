use std::collections::BTreeMap;

use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceEvent, MessageDelta, ReasoningDelta,
    TokenUsage, ToolCallCompleted, ToolCallDelta, ToolCallStarted,
};
use roder_api::sse::{SseDecoder, SseFrame};
use roder_api::tool_schema::ToolNameMapper;
use roder_api::transcript::TranscriptItem;
use serde_json::{Map, Value, json};

use crate::dialect::ChatStreamOptions;

const CHAT_REASONING_FIELDS: [&str; 3] = ["reasoning_content", "reasoning", "reasoning_text"];

#[derive(Debug)]
pub struct ChatStreamState {
    decoder: SseDecoder,
    tool_name_map: ToolNameMapper,
    tool_calls: BTreeMap<u64, PartialChatToolCall>,
    stop_reason: Option<String>,
    provider_response_id: Option<String>,
    usage: Option<TokenUsage>,
    metadata_chunks: Vec<Value>,
    reasoning_field: Option<&'static str>,
    full_reasoning: String,
    reasoning_details: Vec<Value>,
    reasoning_opaque: Option<String>,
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
            reasoning_field: None,
            full_reasoning: String::new(),
            reasoning_details: Vec::new(),
            reasoning_opaque: None,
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
        if let Some((field, reasoning)) = first_nonempty_string(delta, &CHAT_REASONING_FIELDS) {
            if self.reasoning_field.is_none() {
                self.reasoning_field = Some(field);
            }
            self.full_reasoning.push_str(reasoning);
            if self.should_emit_text(reasoning) {
                self.add_estimated_tokens(reasoning);
                events.push(InferenceEvent::ReasoningDelta(ReasoningDelta {
                    text: reasoning.to_string(),
                }));
            }
        }
        if let Some(opaque) = delta.get("reasoning_opaque").and_then(Value::as_str)
            && !opaque.is_empty()
        {
            self.reasoning_opaque = Some(opaque.to_string());
        }
        if let Some(details) = delta.get("reasoning_details").and_then(Value::as_array) {
            for detail in details {
                append_openai_reasoning_detail(&mut self.reasoning_details, detail);
            }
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
        let mut provider_meta = json!({
            "chunks": self.metadata_chunks,
        });
        if let Some(obj) = provider_meta.as_object_mut() {
            if !self.reasoning_details.is_empty() {
                obj.insert(
                    "reasoning_details".to_string(),
                    Value::Array(self.reasoning_details),
                );
            }
            if let Some(opaque) = self.reasoning_opaque {
                obj.insert("reasoning_opaque".to_string(), Value::String(opaque));
            }
            if let Some(field) = self.reasoning_field {
                obj.insert(
                    "reasoning_field".to_string(),
                    Value::String(field.to_string()),
                );
            }
            if !self.full_reasoning.is_empty() {
                obj.insert("reasoning".to_string(), Value::String(self.full_reasoning));
            }
        }
        events.push(InferenceEvent::ProviderMetadata(provider_meta));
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
    let reasoning_tokens = pointer_u32(usage, "/completion_tokens_details/reasoning_tokens")
        .or_else(|| pointer_u32(usage, "/output_tokens_details/reasoning_tokens"))
        .unwrap_or_default();
    Some(
        TokenUsage::new(
            prompt_tokens,
            completion_tokens,
            total_tokens.unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens)),
        )
        .with_cached_prompt_tokens(cached_prompt_tokens)
        .with_reasoning_tokens(reasoning_tokens),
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

fn first_nonempty_string<'a>(
    value: &'a Value,
    keys: &[&'static str],
) -> Option<(&'static str, &'a str)> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| (*key, s))
    })
}

fn is_openai_reasoning_detail(detail: &Value) -> bool {
    let Some(obj) = detail.as_object() else {
        return false;
    };
    let valid_opt_str = |key: &str| match obj.get(key) {
        None | Some(Value::Null) => true,
        Some(v) => v.is_string(),
    };
    if !valid_opt_str("id")
        || !obj.get("format").is_none_or(Value::is_string)
        || !obj.get("index").is_none_or(Value::is_number)
    {
        return false;
    }
    match obj.get("type").and_then(Value::as_str) {
        Some("reasoning.summary") => obj.get("summary").is_some_and(Value::is_string),
        Some("reasoning.encrypted") => obj.get("data").is_some_and(Value::is_string),
        Some("reasoning.text") => {
            obj.get("text").is_some_and(Value::is_string) && valid_opt_str("signature")
        }
        _ => false,
    }
}

fn fill_common_reasoning_detail_fields(target: &mut Map<String, Value>, src: &Map<String, Value>) {
    if target.get("id").is_none_or(Value::is_null)
        && let Some(id) = src.get("id")
        && !id.is_null()
    {
        target.insert("id".to_string(), id.clone());
    }
    if target
        .get("format")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
        && let Some(fmt) = src.get("format")
        && fmt.as_str().is_some_and(|s| !s.is_empty())
    {
        target.insert("format".to_string(), fmt.clone());
    }
    if target.get("index").is_none_or(Value::is_null)
        && let Some(idx) = src.get("index")
        && !idx.is_null()
    {
        target.insert("index".to_string(), idx.clone());
    }
}

fn same_reasoning_detail_slot(last: &Map<String, Value>, src: &Map<String, Value>) -> bool {
    let last_idx = last.get("index").filter(|v| !v.is_null());
    let src_idx = src.get("index").filter(|v| !v.is_null());
    if let (Some(a), Some(b)) = (last_idx, src_idx)
        && a != b
    {
        return false;
    }
    let last_id = last
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let src_id = src
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if let (Some(a), Some(b)) = (last_id, src_id)
        && a != b
    {
        return false;
    }
    true
}

/// Coalesces OpenRouter `reasoning_details` deltas into logical entries matching
/// OpenRouter / `pi-ai` replay expectations (`reasoning.text` and `reasoning.summary`
/// concatenate sequentially while `reasoning.encrypted` stays discrete).
pub(crate) fn append_openai_reasoning_detail(details: &mut Vec<Value>, detail: &Value) {
    if !is_openai_reasoning_detail(detail) {
        return;
    }
    let Some(src) = detail.as_object() else {
        return;
    };
    let kind = src.get("type").and_then(Value::as_str);
    if kind == Some("reasoning.text")
        && let Some(last) = details.last_mut().and_then(Value::as_object_mut)
        && last.get("type").and_then(Value::as_str) == Some("reasoning.text")
        && same_reasoning_detail_slot(last, src)
    {
        let existing = last.get("text").and_then(Value::as_str).unwrap_or("");
        let delta = src.get("text").and_then(Value::as_str).unwrap_or("");
        last.insert(
            "text".to_string(),
            Value::String(format!("{existing}{delta}")),
        );
        if last
            .get("signature")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
            && let Some(sig) = src.get("signature")
            && sig.as_str().is_some_and(|s| !s.is_empty())
        {
            last.insert("signature".to_string(), sig.clone());
        }
        fill_common_reasoning_detail_fields(last, src);
        return;
    }
    if kind == Some("reasoning.summary")
        && let Some(last) = details.last_mut().and_then(Value::as_object_mut)
        && last.get("type").and_then(Value::as_str) == Some("reasoning.summary")
        && same_reasoning_detail_slot(last, src)
    {
        let existing = last.get("summary").and_then(Value::as_str).unwrap_or("");
        let delta = src.get("summary").and_then(Value::as_str).unwrap_or("");
        last.insert(
            "summary".to_string(),
            Value::String(format!("{existing}{delta}")),
        );
        fill_common_reasoning_detail_fields(last, src);
        return;
    }
    details.push(detail.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_reasoning_details_text_and_tracks_field_and_opaque() {
        let mut state = ChatStreamState::new(ToolNameMapper::default());
        for chunk in [
            json!({
                "id": "gen-1",
                "choices": [{ "delta": {
                    "reasoning": "step 1 ",
                    "reasoning_details": [{ "type": "reasoning.text", "text": "step 1 ", "format": "unknown", "index": 0 }]
                }}]
            }),
            json!({
                "id": "gen-1",
                "choices": [{ "delta": {
                    "reasoning": "step 2",
                    "reasoning_details": [
                        { "type": "reasoning.text", "text": "step 2", "signature": "sig-1", "index": 0 },
                        { "type": "reasoning.encrypted", "data": "enc-blob" }
                    ],
                    "reasoning_opaque": "op-9"
                }, "finish_reason": "stop" }]
            }),
        ] {
            state.push_sse_data(&chunk.to_string()).unwrap();
        }
        let events = state.finish();
        let meta = events
            .iter()
            .find_map(|ev| match ev {
                InferenceEvent::ProviderMetadata(v) => Some(v),
                _ => None,
            })
            .expect("ProviderMetadata");
        assert_eq!(meta["reasoning_field"], "reasoning");
        assert_eq!(meta["reasoning"], "step 1 step 2");
        assert_eq!(meta["reasoning_opaque"], "op-9");
        let details = meta["reasoning_details"].as_array().unwrap();
        assert_eq!(details.len(), 2);
        assert_eq!(details[0]["text"], "step 1 step 2");
        assert_eq!(details[0]["signature"], "sig-1");
        assert_eq!(details[1]["type"], "reasoning.encrypted");
    }

    #[test]
    fn emits_reasoning_text_delta_key() {
        let mut state = ChatStreamState::new(ToolNameMapper::default());
        let evs = state
            .push_sse_data(
                &json!({
                    "choices": [{ "delta": { "reasoning_text": "alt field" }, "finish_reason": "stop" }]
                })
                .to_string(),
            )
            .unwrap();
        assert!(
            evs.iter()
                .any(|e| matches!(e, InferenceEvent::ReasoningDelta(d) if d.text == "alt field"))
        );
        let finished = state.finish();
        let meta = finished
            .iter()
            .find_map(|ev| match ev {
                InferenceEvent::ProviderMetadata(v) => Some(v),
                _ => None,
            })
            .unwrap();
        assert_eq!(meta["reasoning_field"], "reasoning_text");
        assert_eq!(meta["reasoning"], "alt field");
    }

    #[test]
    fn does_not_merge_reasoning_details_with_distinct_index_or_id() {
        let mut details = Vec::new();
        append_openai_reasoning_detail(
            &mut details,
            &json!({ "type": "reasoning.text", "id": "r0", "index": 0, "text": "first " }),
        );
        append_openai_reasoning_detail(
            &mut details,
            &json!({ "type": "reasoning.text", "id": "r0", "index": 0, "text": "cont" }),
        );
        append_openai_reasoning_detail(
            &mut details,
            &json!({ "type": "reasoning.text", "id": "r0", "index": 1, "text": "second index" }),
        );
        append_openai_reasoning_detail(
            &mut details,
            &json!({ "type": "reasoning.text", "id": "r1", "index": 1, "text": "distinct id" }),
        );
        assert_eq!(details.len(), 3);
        assert_eq!(details[0]["text"], "first cont");
        assert_eq!(details[1]["text"], "second index");
        assert_eq!(details[2]["text"], "distinct id");
    }
}
