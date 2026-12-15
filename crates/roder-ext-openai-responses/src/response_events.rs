//! Responses SSE event state machine and frame parser.

use std::collections::{HashMap, HashSet};

use roder_api::inference::{
    CompletionMetadata, HostedToolCallStarted, InferenceEvent, InferenceFailure, MessageDelta,
    ReasoningDelta, ToolCallCompleted, ToolCallDelta,
};
use roder_api::sse::SseFrame;
use roder_api::tool_schema::ToolNameMapper;
use serde_json::{Value, json};

use crate::computer::{computer_protocol_error, started_computer_call};
use crate::provider_errors::error_body_excerpt;
use crate::response_extract::{
    FINAL_ANSWER_PHASE, compaction_event, extract_hosted_tool_calls, extract_tool_calls,
    extract_usage, is_compaction_item, message_deltas_from_response, stream_error_message,
};
use crate::response_tools::{
    emit_hosted_tool_completed_events, emit_hosted_tool_start_once, emit_tool_call_once,
    extract_tool_calls_from_item, hosted_tool_call_completed_from_item,
    hosted_tool_call_started_from_item, message_delta_from_done_item, record_output_item,
    started_custom_tool_call, started_function_call,
};

#[derive(Default)]
pub struct ResponsesStreamState {
    pub(crate) terminal: bool,
    pub(crate) response_id: Option<String>,
    pub(crate) successful: bool,
    pub(crate) response_output: Vec<Value>,
    pub(crate) streamed_final_text: bool,
    pub(crate) current_message_phase: String,
    pub(crate) message_phases: HashMap<String, String>,
    pub(crate) streamed_message_ids: HashSet<String>,
    pub(crate) tool_arguments: HashMap<String, String>,
    pub(crate) tool_names: HashMap<String, String>,
    pub(crate) tool_call_ids: HashMap<String, String>,
    pub(crate) tool_name_map: ToolNameMapper,
    pub(crate) emitted_tool_calls: HashMap<String, ToolCallCompleted>,
    pub(crate) protocol_failure: Option<String>,
    pub(crate) emitted_hosted_tool_start_ids: HashSet<String>,
    pub(crate) emitted_hosted_tool_complete_ids: HashSet<String>,
    pub(crate) reasoning_delta_keys: HashSet<String>,
    pub(crate) completed_output_ids: HashSet<String>,
    /// Completed `tool_search_call` items without provider-side results:
    /// the client must execute the search and continue the turn.
    pub(crate) pending_client_tool_searches: Vec<Value>,
}

pub(crate) fn is_client_executed_tool_search(item: &Value) -> bool {
    item.get("type").and_then(Value::as_str) == Some("tool_search_call")
        && item.get("execution").and_then(Value::as_str) == Some("client")
        && item.get("status").and_then(Value::as_str) != Some("failed")
}

#[derive(Debug, PartialEq)]
pub(crate) struct SseEvent {
    pub(crate) event: Option<String>,
    pub(crate) data: Value,
}

pub(crate) fn sse_event_from_frame(frame: SseFrame) -> anyhow::Result<Option<SseEvent>> {
    if frame.is_done() || frame.data.trim().is_empty() {
        return Ok(None);
    }
    let data = serde_json::from_str(&frame.data).map_err(|err| {
        anyhow::anyhow!(
            "failed to parse Responses SSE data as JSON: {err}; data: {}",
            error_body_excerpt(&frame.data)
        )
    })?;
    Ok(Some(SseEvent {
        event: frame.event,
        data,
    }))
}

pub(crate) fn events_from_sse_event(
    event: &SseEvent,
    state: &mut ResponsesStreamState,
) -> Vec<InferenceEvent> {
    let kind = event
        .data
        .get("type")
        .and_then(|value| value.as_str())
        .or(event.event.as_deref())
        .unwrap_or_default();

    if let Some(message) = computer_protocol_error(kind, &event.data) {
        state.protocol_failure = Some(message.clone());
        return vec![InferenceEvent::Failed(InferenceFailure { message })];
    }
    match kind {
        "response.created" => {
            state.response_id = event
                .data
                .pointer("/response/id")
                .and_then(Value::as_str)
                .map(String::from);
            Vec::new()
        }
        "response.output_text.delta" => {
            let phase = output_text_phase(&event.data, state);
            if let Some(item_id) = event.data.get("item_id").and_then(Value::as_str) {
                state.streamed_message_ids.insert(item_id.to_string());
            }
            event
                .data
                .get("delta")
                .and_then(|value| value.as_str())
                .map(|text| {
                    if is_final_answer_phase(&phase) {
                        state.streamed_final_text = true;
                    }
                    InferenceEvent::MessageDelta(MessageDelta {
                        text: text.to_string(),
                        phase: (!phase.is_empty()).then_some(phase),
                    })
                })
                .into_iter()
                .collect()
        }
        "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
            if let Some(key) = reasoning_content_key(kind, &event.data) {
                state.reasoning_delta_keys.insert(key);
            }
            event
                .data
                .get("delta")
                .and_then(|value| value.as_str())
                .map(|text| {
                    InferenceEvent::ReasoningDelta(ReasoningDelta {
                        text: text.to_string(),
                    })
                })
                .into_iter()
                .collect()
        }
        "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
            let key = reasoning_content_key(kind, &event.data);
            if key
                .as_ref()
                .is_some_and(|key| state.reasoning_delta_keys.contains(key))
            {
                return Vec::new();
            }
            event
                .data
                .get("text")
                .and_then(|value| value.as_str())
                .map(|text| {
                    InferenceEvent::ReasoningDelta(ReasoningDelta {
                        text: text.to_string(),
                    })
                })
                .into_iter()
                .collect()
        }
        "response.output_item.added" => {
            if let Some(item) = event.data.get("item") {
                record_output_item(item, state);
                if is_compaction_item(item) {
                    return vec![compaction_event(item, "started")];
                }
                if let Some(call) = hosted_tool_call_started_from_item(item) {
                    return emit_hosted_tool_start_once(call, state)
                        .into_iter()
                        .collect();
                }
                if let Some(call) = started_computer_call(item) {
                    return vec![InferenceEvent::ToolCallStarted(call)];
                }
                if let Some(call) = started_function_call(item, state) {
                    return vec![InferenceEvent::ToolCallStarted(call)];
                }
                if let Some(call) = started_custom_tool_call(item, state) {
                    return vec![InferenceEvent::ToolCallStarted(call)];
                }
            }
            Vec::new()
        }
        "response.web_search_call.searching" => event
            .data
            .get("item_id")
            .and_then(Value::as_str)
            .map(|id| HostedToolCallStarted {
                id: id.to_string(),
                name: "web_search".to_string(),
            })
            .and_then(|call| emit_hosted_tool_start_once(call, state))
            .into_iter()
            .collect(),
        "response.function_call_arguments.delta" | "response.custom_tool_call_input.delta" => {
            if let Some(item_id) = event.data.get("item_id").and_then(Value::as_str)
                && let Some(delta) = event.data.get("delta").and_then(Value::as_str)
            {
                state
                    .tool_arguments
                    .entry(item_id.to_string())
                    .or_default()
                    .push_str(delta);
                let id = state
                    .tool_call_ids
                    .get(item_id)
                    .cloned()
                    .unwrap_or_else(|| item_id.to_string());
                return vec![InferenceEvent::ToolCallDelta(ToolCallDelta {
                    id,
                    arguments_delta: delta.to_string(),
                })];
            }
            Vec::new()
        }
        "response.custom_tool_call_input.done" => {
            if let (Some(id), Some(input)) = (
                event.data.get("item_id").and_then(Value::as_str),
                event.data.get("input").and_then(Value::as_str),
            ) {
                state
                    .tool_arguments
                    .insert(id.to_string(), input.to_string());
            }
            Vec::new()
        }
        "response.function_call_arguments.done" => {
            if let (Some(id), Some(arguments)) = (
                event.data.get("item_id").and_then(Value::as_str),
                event.data.get("arguments").and_then(Value::as_str),
            ) {
                state
                    .tool_arguments
                    .insert(id.to_string(), arguments.to_string());
            }
            Vec::new()
        }
        "response.output_item.done" => {
            let mut events = Vec::new();
            if let Some(item) = event.data.get("item") {
                let mut item = item.clone();
                let argument_field = if item["type"] == "custom_tool_call" {
                    "input"
                } else {
                    "arguments"
                };
                if matches!(
                    item["type"].as_str(),
                    Some("custom_tool_call" | "function_call")
                ) && item.get(argument_field).is_none()
                    && let Some(input) = item
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|id| state.tool_arguments.get(id))
                {
                    item[argument_field] = json!(input);
                }
                let item = &item;
                record_output_item(item, state);
                if is_compaction_item(item) {
                    events.push(compaction_event(item, "completed"));
                }
                if let Some(message) = message_delta_from_done_item(item, state) {
                    events.push(message);
                }
                if is_client_executed_tool_search(item) {
                    state.pending_client_tool_searches.push(item.clone());
                    if let Some(started) = hosted_tool_call_started_from_item(item)
                        && let Some(event) = emit_hosted_tool_start_once(started, state)
                    {
                        events.push(event);
                    }
                } else if let Some(call) = hosted_tool_call_completed_from_item(item) {
                    events.extend(emit_hosted_tool_completed_events(call, state));
                }
                events.extend(
                    extract_tool_calls_from_item(item, &state.tool_name_map)
                        .into_iter()
                        .filter_map(|call| emit_tool_call_once(call, state)),
                );
                if let Some(completed) = completed_output_item(item, state) {
                    events.push(completed);
                }
            }
            events
        }
        "response.completed" | "response.done" | "response.incomplete"
            if event
                .data
                .get("response")
                .unwrap_or(&event.data)
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str)
                == Some("reasoning_deadline_exceeded") =>
        {
            state.terminal = true;
            vec![InferenceEvent::Failed(InferenceFailure {
                message: "Persistent reasoning deadline expired (reasoning_deadline_exceeded). Review completed work before starting a new turn.".into(),
            })]
        }
        "response.completed" | "response.done" => {
            let response = event.data.get("response").unwrap_or(&event.data);
            finalize_successful_response(response, state, None)
        }
        "response.incomplete" => {
            let response = event.data.get("response").unwrap_or(&event.data);
            if response
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str)
                == Some("max_output_tokens")
            {
                finalize_successful_response(response, state, Some("max_tokens"))
            } else {
                state.terminal = true;
                vec![InferenceEvent::Failed(InferenceFailure {
                    message: stream_error_message(&event.data, kind),
                })]
            }
        }
        "response.failed" | "error" => {
            state.terminal = true;
            vec![InferenceEvent::Failed(InferenceFailure {
                message: stream_error_message(&event.data, kind),
            })]
        }
        _ => Vec::new(),
    }
}

fn finalize_successful_response(
    response: &Value,
    state: &mut ResponsesStreamState,
    stop_reason_override: Option<&str>,
) -> Vec<InferenceEvent> {
    state.terminal = true;
    state.successful = true;
    let mut events = Vec::new();
    events.extend(message_deltas_from_response(response, state));
    if let Some(output) = response.get("output").and_then(Value::as_array) {
        for item in output {
            if let Some(completed) = completed_output_item(item, state) {
                events.push(completed);
            }
            if is_client_executed_tool_search(item)
                && !state.pending_client_tool_searches.iter().any(|pending| {
                    pending.get("call_id").or_else(|| pending.get("id"))
                        == item.get("call_id").or_else(|| item.get("id"))
                })
            {
                state.pending_client_tool_searches.push(item.clone());
                if let Some(started) = hosted_tool_call_started_from_item(item)
                    && let Some(event) = emit_hosted_tool_start_once(started, state)
                {
                    events.push(event);
                }
            }
        }
        if !output.is_empty() {
            state.response_output = output.clone();
        }
    }
    for call in extract_hosted_tool_calls(response) {
        events.extend(emit_hosted_tool_completed_events(call, state));
    }
    for call in extract_tool_calls(response, &state.tool_name_map) {
        if stop_reason_override == Some("max_tokens")
            && serde_json::from_str::<Value>(&call.arguments).is_err()
        {
            continue;
        }
        if let Some(call) = emit_tool_call_once(call, state) {
            events.push(call);
        }
    }
    if let Some(usage) = extract_usage(response) {
        events.push(InferenceEvent::Usage(usage));
    }
    let mut metadata = response.clone();
    if let Some(object) = metadata.as_object_mut() {
        object.insert("output".into(), json!(state.response_output));
    }
    events.push(InferenceEvent::ProviderMetadata(metadata));
    let stop_reason = stop_reason_override.map(str::to_string).or_else(|| {
        response
            .get("status")
            .and_then(|value| value.as_str())
            .map(str::to_string)
    });
    events.push(InferenceEvent::Completed(CompletionMetadata {
        stop_reason,
        provider_response_id: response
            .get("id")
            .and_then(|value| value.as_str())
            .map(str::to_string),
    }));
    events
}

fn completed_output_item(item: &Value, state: &mut ResponsesStreamState) -> Option<InferenceEvent> {
    let key = item
        .get("id")
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| item.to_string());
    if !state.completed_output_ids.insert(key) {
        return None;
    }
    state.response_output.push(item.clone());
    if is_compaction_item(item) {
        return None;
    }
    Some(InferenceEvent::OutputItemCompleted(item.clone()))
}

pub(crate) fn reasoning_content_key(kind: &str, data: &Value) -> Option<String> {
    let item_id = data.get("item_id").and_then(Value::as_str)?;
    let content_index = data
        .get("content_index")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let kind = kind
        .strip_suffix(".delta")
        .or_else(|| kind.strip_suffix(".done"))
        .unwrap_or(kind);
    Some(format!("{kind}:{item_id}:{content_index}"))
}

pub(crate) fn output_text_phase(data: &Value, state: &ResponsesStreamState) -> String {
    data.get("item_id")
        .and_then(Value::as_str)
        .and_then(|item_id| state.message_phases.get(item_id))
        .cloned()
        .unwrap_or_else(|| state.current_message_phase.clone())
}

pub(crate) fn is_final_answer_phase(phase: &str) -> bool {
    phase.is_empty() || phase == FINAL_ANSWER_PHASE
}
