//! Transcript-to-Responses `input` replay mapping.

mod helpers;

use std::collections::{HashMap, HashSet};

use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};

use crate::computer::{computer_call_ids, computer_notes_message, computer_output};
use crate::dialect::ResponsesDialect;
use crate::instructions::user_message_content;
use crate::request_mapping::replay_api_name;
use crate::response_extract::{FINAL_ANSWER_PHASE, is_compaction_item, is_compaction_type};

pub(crate) use helpers::{
    bounded_response_item_id, completed_tool_call_ids, custom_tool_call_ids,
    fallback_function_call_item_id, known_tool_call_ids, raw_output, replay_provider_output_item,
    tool_output_image_block,
};
use helpers::{
    consume_raw_message, consume_raw_reasoning, paired_search_ids, raw_message_summaries,
    raw_reasoning_summaries,
};

pub(crate) fn response_input_items(
    request: &AgentInferenceRequest,
    tool_name_map: &ToolNameMapper,
    dialect: &dyn ResponsesDialect,
    supports_images: bool,
) -> Vec<Value> {
    let mut items = Vec::new();
    let persistent = request.model.provider == roder_api::PROVIDER_OPENAI
        && crate::request_mapping::persistent_enabled(request, dialect);
    let mut explicit_boundary_end = 0;
    let mut provider_output_call_ids = HashSet::new();
    let completed_tool_call_ids = completed_tool_call_ids(&request.transcript);
    let known_tool_call_ids = known_tool_call_ids(&request.transcript);
    let custom_tool_call_ids = custom_tool_call_ids(&request.transcript);
    let computer_ids = computer_call_ids(&request.transcript);
    let mut replayed_item_ids = HashSet::new();
    let search_ids = paired_search_ids(&request.transcript);
    let mut raw_reasoning = raw_reasoning_summaries(&request.transcript);
    let mut raw_messages = if dialect.replays_raw_assistant_messages() {
        raw_message_summaries(&request.transcript)
    } else {
        HashMap::new()
    };
    let raw_calls: HashSet<_> = raw_output(&request.transcript)
        .filter(|item| {
            matches!(
                item["type"].as_str(),
                Some("function_call" | "custom_tool_call" | "computer_call")
            )
        })
        .filter_map(|item| item.get("call_id").and_then(Value::as_str))
        .collect();

    for conversation_item in &request.transcript {
        let mapped = match conversation_item {
            roder_api::transcript::TranscriptItem::UserMessage(message) => Some(json!({
                "type": "message",
                "role": "user",
                "content": user_message_content(message, supports_images)
            })),
            roder_api::transcript::TranscriptItem::AssistantMessage(message)
                if !consume_raw_message(&mut raw_messages, message) =>
            {
                Some(json!({
                    "type": "message",
                    "role": "assistant",
                    "phase": message.phase.as_deref().unwrap_or(FINAL_ANSWER_PHASE),
                    "content": [{ "type": "output_text", "text": message.text }]
                }))
            }
            roder_api::transcript::TranscriptItem::ReasoningSummary(summary)
                if !consume_raw_reasoning(&mut raw_reasoning, &summary.text) =>
            {
                Some(json!({
                    "type": "reasoning",
                    "summary": [{ "type": "summary_text", "text": summary.text }]
                }))
            }
            roder_api::transcript::TranscriptItem::ToolCall(call) => {
                if provider_output_call_ids.contains(&call.id)
                    || raw_calls.contains(call.id.as_str())
                    || !completed_tool_call_ids.contains(&call.id)
                {
                    None
                } else {
                    if computer_ids.contains(&call.id) {
                        let arguments: Value =
                            serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
                        items.push(
                            json!({"type":"computer_call", "id":format!("cu_{}",call.id),
                            "call_id":call.id,"actions":arguments["actions"],"status":"completed"}),
                        );
                        continue;
                    }
                    let item_id = fallback_function_call_item_id(&call.id);
                    let name = replay_api_name(tool_name_map, &call.name);
                    Some(json!({
                        "type": "function_call",
                        "id": item_id,
                        "call_id": call.id,
                        "name": name,
                        "arguments": call.arguments,
                        "status": "completed"
                    }))
                }
            }
            roder_api::transcript::TranscriptItem::ToolResult(result) => {
                if computer_ids.contains(&result.id) {
                    if let Some(output) = computer_output(result) {
                        items.push(output);
                        if result.is_error {
                            items.push(json!({"type":"message","role":"user","content":[{
                                "type":"input_text", "text":format!("Computer execution failed; inspect the returned screen before continuing: {}", result.result)}]}));
                        } else if let Some(notes) = computer_notes_message(result) {
                            items.push(notes);
                        }
                    }
                    continue;
                }
                if known_tool_call_ids.contains(&result.id) {
                    // Results for freeform/custom calls must be replayed as
                    // `custom_tool_call_output`, not `function_call_output`.
                    let is_custom = custom_tool_call_ids.contains(&result.id);
                    let output_type = if is_custom {
                        "custom_tool_call_output"
                    } else {
                        "function_call_output"
                    };
                    // A `view_image` result carries an image content block:
                    // forward it as an `input_image` so the model sees the
                    // pixels. Custom-tool outputs stay plain strings.
                    let output = tool_output_image_block(result)
                        .filter(|_| supports_images && !is_custom)
                        .map(|image| {
                            json!([
                                { "type": "input_text", "text": result.result },
                                image
                            ])
                        })
                        .unwrap_or_else(|| Value::String(result.result.clone()));
                    Some(json!({
                        "type": output_type,
                        "call_id": result.id,
                        "output": output
                    }))
                } else {
                    None
                }
            }
            roder_api::transcript::TranscriptItem::ContextCompaction(compaction) => Some(json!({
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": format!("Context summary:\n{}", compaction.summary) }]
            })),
            roder_api::transcript::TranscriptItem::ProviderMetadata(metadata) => {
                if let Some(window) = metadata.get("compacted_input").and_then(Value::as_array) {
                    items.clear();
                    items.extend(window.iter().cloned());
                    explicit_boundary_end = items.len();
                    provider_output_call_ids.clear();
                    replayed_item_ids.clear();
                    for item in window {
                        if let Some(id) = item.get("id").and_then(Value::as_str) {
                            replayed_item_ids.insert(id.to_string());
                        }
                        if let Some(id) = item.get("call_id").and_then(Value::as_str) {
                            provider_output_call_ids.insert(id.to_string());
                        }
                    }
                    continue;
                }
                append_provider_output_items(
                    metadata,
                    &mut items,
                    &mut provider_output_call_ids,
                    &mut replayed_item_ids,
                    ReplayFilter {
                        completed_tool_call_ids: &completed_tool_call_ids,
                        tool_name_map,
                        dialect,
                        completed_search_ids: &search_ids,
                        persistent,
                    },
                );
                None
            }
            _ => None,
        };
        if let Some(item) = mapped {
            items.push(item);
        }
    }

    // OpenAI server-side compaction: after the latest compaction item, drop the
    // pre-compact window so the next request does not re-send (and re-compact)
    // the full history. The opaque compaction item carries prior state.
    if let Some(idx) = items.iter().rposition(is_compaction_item)
        && idx >= explicit_boundary_end
    {
        items = items[idx..].to_vec();
    }

    // Normalize foreign provider output after compaction so restored windows
    // are covered too. Call IDs must remain paired with their tool outputs.
    if dialect.normalizes_foreign_output() {
        for item in &mut items {
            if item["type"] == "reasoning"
                && let Some(object) = item.as_object_mut()
            {
                object.remove("status");
            }
            if let Some(id) = item.get("id").and_then(Value::as_str)
                && id.len() > 64
            {
                item["id"] = json!(bounded_response_item_id(id));
            }
        }
    }

    items
}

struct ReplayFilter<'a> {
    persistent: bool,
    completed_tool_call_ids: &'a HashSet<String>,
    tool_name_map: &'a ToolNameMapper,
    dialect: &'a dyn ResponsesDialect,
    completed_search_ids: &'a HashSet<String>,
}

fn append_provider_output_items(
    metadata: &Value,
    items: &mut Vec<Value>,
    provider_output_call_ids: &mut HashSet<String>,
    replayed_item_ids: &mut HashSet<String>,
    filter: ReplayFilter<'_>,
) {
    let ReplayFilter {
        persistent,
        completed_tool_call_ids,
        tool_name_map,
        dialect,
        completed_search_ids,
    } = filter;
    let Some(output) = metadata.get("output").and_then(Value::as_array) else {
        return;
    };
    for item in output {
        let key = item
            .get("id")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| item.to_string());
        if replayed_item_ids.contains(&key) {
            continue;
        }
        let before = items.len();
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                    continue;
                };
                if !completed_tool_call_ids.contains(call_id) {
                    continue;
                }
                if !provider_output_call_ids.insert(call_id.to_string()) {
                    continue;
                }
                let mut item = item.clone();
                if let Some(name) = item.get("name").and_then(Value::as_str) {
                    item["name"] = json!(replay_api_name(tool_name_map, name));
                }
                items.push(item);
            }
            Some("computer_call") => {
                let Some(call_id) = item["call_id"].as_str() else {
                    continue;
                };
                if completed_tool_call_ids.contains(call_id)
                    && provider_output_call_ids.insert(call_id.to_string())
                {
                    items.push(item.clone());
                }
            }
            Some("custom_tool_call") => {
                let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                    continue;
                };
                if !completed_tool_call_ids.contains(call_id) {
                    continue;
                }
                if !provider_output_call_ids.insert(call_id.to_string()) {
                    continue;
                }
                let mut item = item.clone();
                if let Some(name) = item.get("name").and_then(Value::as_str) {
                    item["name"] = json!(replay_api_name(tool_name_map, name));
                }
                items.push(item);
            }
            Some("tool_search_call" | "tool_search_output")
                if item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| completed_search_ids.contains(id)) =>
            {
                items.push(item.clone());
            }
            Some("message")
                if dialect.replays_raw_assistant_messages() && item["role"] == "assistant" =>
            {
                items.push(item.clone())
            }
            Some("reasoning") => items.push(replay_provider_output_item(item, dialect)),
            Some(
                "reasoning_deadline"
                | "current_time_reminder"
                | "clock_call"
                | "clock_call_output"
                | "web_search_call",
            ) if persistent => items.push(item.clone()),
            Some(kind) if is_compaction_type(kind) => {
                items.push(replay_provider_output_item(item, dialect))
            }
            _ => {}
        }
        if items.len() != before {
            replayed_item_ids.insert(key);
        }
    }
}
