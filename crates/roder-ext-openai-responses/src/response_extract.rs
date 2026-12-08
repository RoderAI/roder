//! Extraction helpers for Responses items, usage, compaction, and stream errors.

use roder_api::inference::{
    CompactionProgress, HostedToolCallCompleted, InferenceEvent, MessageDelta, TokenUsage,
    ToolCallCompleted,
};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::Value;

use crate::response_events::{ResponsesStreamState, is_client_executed_tool_search};
use crate::response_tools::{
    extract_tool_calls_from_item, hosted_tool_call_completed_from_item,
    message_delta_from_done_item,
};

pub(crate) const FINAL_ANSWER_PHASE: &str = "final_answer";

pub(crate) fn stream_error_message(data: &Value, fallback: &str) -> String {
    data.get("response")
        .and_then(|response| response.get("error"))
        .or_else(|| data.get("error"))
        .and_then(|error| {
            error
                .get("message")
                .and_then(|message| message.as_str())
                .or_else(|| error.as_str())
        })
        .or_else(|| data.get("message").and_then(|message| message.as_str()))
        .unwrap_or(fallback)
        .to_string()
}

pub(crate) fn is_compaction_item(item: &Value) -> bool {
    item.get("type")
        .and_then(Value::as_str)
        .is_some_and(is_compaction_type)
}

pub(crate) fn is_compaction_type(kind: &str) -> bool {
    kind.contains("compaction")
}

pub(crate) fn compaction_event(item: &Value, status: &str) -> InferenceEvent {
    InferenceEvent::Compaction(CompactionProgress {
        status: status.to_string(),
        item_id: item.get("id").and_then(Value::as_str).map(str::to_string),
        tokens_before: None,
        tokens_after: None,
        duration_ms: None,
        // Attach the candidate for validation; compaction_stream publishes a
        // durable replay boundary only after response.completed.
        item: Some(item.clone()),
    })
}

pub(crate) fn message_deltas_from_response(
    value: &Value,
    state: &mut ResponsesStreamState,
) -> Vec<InferenceEvent> {
    let Some(output) = value.get("output").and_then(Value::as_array) else {
        let text = value
            .get("output_text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if state.streamed_final_text || text.is_empty() {
            return Vec::new();
        }
        state.streamed_final_text = true;
        return vec![InferenceEvent::MessageDelta(MessageDelta {
            text: text.to_string(),
            phase: Some(FINAL_ANSWER_PHASE.to_string()),
        })];
    };

    output
        .iter()
        .filter_map(|item| message_delta_from_done_item(item, state))
        .collect()
}

pub(crate) fn extract_tool_calls(
    value: &Value,
    tool_name_map: &ToolNameMapper,
) -> Vec<ToolCallCompleted> {
    let Some(output) = value.get("output").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    output
        .iter()
        .flat_map(|item| extract_tool_calls_from_item(item, tool_name_map))
        .collect()
}

pub(crate) fn extract_hosted_tool_calls(value: &Value) -> Vec<HostedToolCallCompleted> {
    let Some(output) = value.get("output").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    output
        .iter()
        // Client-executed searches complete only after the local search.
        .filter(|item| !is_client_executed_tool_search(item))
        .filter_map(hosted_tool_call_completed_from_item)
        .collect()
}

pub(crate) fn output_text_from_message_item(item: &Value) -> Option<String> {
    let content = item.get("content")?;
    if let Some(text) = content.as_str() {
        return (!text.is_empty()).then(|| text.to_string());
    }
    let content = content.as_array()?;
    let mut parts = Vec::new();
    for block in content {
        if let Some(text) = block
            .get("text")
            .or_else(|| block.get("output_text"))
            .and_then(Value::as_str)
        {
            parts.push(text.to_string());
        }
    }
    (!parts.is_empty()).then(|| parts.join(""))
}

pub(crate) fn extract_usage(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage")?;
    let prompt_tokens = number_to_u32(usage.get("input_tokens"));
    let completion_tokens = number_to_u32(usage.get("output_tokens"));
    let total_tokens = number_to_u32(usage.get("total_tokens"))
        .or_else(|| Some(prompt_tokens? + completion_tokens?));
    let cached_prompt_tokens =
        number_to_u32(usage.pointer("/input_tokens_details/cached_tokens")).unwrap_or_default();
    let reasoning_tokens =
        number_to_u32(usage.pointer("/output_tokens_details/reasoning_tokens")).unwrap_or_default();
    Some(
        TokenUsage::new(
            prompt_tokens.unwrap_or_default(),
            completion_tokens.unwrap_or_default(),
            total_tokens.unwrap_or_default(),
        )
        .with_cached_prompt_tokens(cached_prompt_tokens)
        .with_reasoning_tokens(reasoning_tokens)
        .with_service_tier(
            value
                .get("service_tier")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
    )
}

fn number_to_u32(value: Option<&Value>) -> Option<u32> {
    value?.as_u64().and_then(|n| u32::try_from(n).ok())
}
