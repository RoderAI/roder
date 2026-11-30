use std::collections::HashMap;
use std::time::Duration;

use futures::StreamExt;
use roder_api::inference::{AgentInferenceRequest, InferenceEvent, InferenceEventStream};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use roder_api::tool_schema::ToolNameMapper;
use roder_api::tools::ToolChoice;
use roder_api::transcript::TranscriptItem;
use serde_json::{Value, json};

use super::stream::ChatStreamState;

/// Synthetic content used when a tool call has no recorded result. OpenAI-compatible
/// chat completions (including OpenCode DeepSeek gateways) reject an assistant
/// `tool_calls` message unless every id is answered by a following `role: tool`
/// message.
pub(super) const MISSING_TOOL_RESULT_PLACEHOLDER: &str =
    "(no tool result was recorded for this call)";

pub(super) async fn stream_chat_completions(
    provider_name: &str,
    base_url: &str,
    api_key: &str,
    headers: Vec<(String, String)>,
    request: AgentInferenceRequest,
) -> anyhow::Result<InferenceEventStream> {
    let (tools, tool_name_map) = chat_tools(&request);
    let mut body = json!({
        "model": request.model.model,
        "messages": chat_messages(&request, &tool_name_map),
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = chat_tool_choice(&request.tool_choice, &tool_name_map);
        body["parallel_tool_calls"] = json!(request.runtime.parallel_tool_calls.unwrap_or(true));
    }
    if let Some(max_tokens) = request.output.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(temperature) = request.output.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(top_p) = request.output.top_p {
        body["top_p"] = json!(top_p);
    }
    if let Some(response_format) = request.output.response_format {
        body["response_format"] = response_format;
    }

    let client = roder_http_kit::shared_http_client();
    let mut http = client
        .post(format!(
            "{}/chat/completions",
            base_url.trim_end_matches('/')
        ))
        .bearer_auth(api_key)
        .json(&body);
    for (key, value) in headers {
        http = http.header(key, value);
    }
    let response =
        send_chat_completion_request(provider_name, http, request.runtime.reliability.as_ref())
            .await?;

    let retry_events = response.retry_events;
    let mut bytes = response.response.bytes_stream();
    let stream = async_stream::try_stream! {
        for retry_event in retry_events {
            yield InferenceEvent::ProviderMetadata(retry_event);
        }
        let mut state = ChatStreamState::new(tool_name_map);
        while let Some(chunk) = bytes.next().await {
            let chunk = chunk?;
            for event in state.push_chunk(&chunk)? {
                yield event;
            }
        }
        for event in state.finish()? {
            yield event;
        }
    };

    Ok(Box::pin(stream))
}

pub(super) struct RetriedResponse {
    pub(super) response: reqwest::Response,
    pub(super) retry_events: Vec<Value>,
}

pub(super) async fn send_chat_completion_request(
    provider_name: &str,
    request: reqwest::RequestBuilder,
    policy: Option<&ReliabilityRequestPolicy>,
) -> anyhow::Result<RetriedResponse> {
    let policy = policy.cloned().unwrap_or_default();
    let attempts = policy.provider_retry_max_attempts.max(1);
    let mut last_error = None;
    let mut retry_events = Vec::new();
    for attempt in 1..=attempts {
        let Some(request) = request.try_clone() else {
            return request
                .send()
                .await
                .map(|response| RetriedResponse {
                    response,
                    retry_events,
                })
                .map_err(Into::into);
        };
        match request.send().await {
            Ok(response) if response.status().is_success() => {
                return Ok(RetriedResponse {
                    response,
                    retry_events,
                });
            }
            Ok(response) => {
                let status = response.status();
                let text = response.text().await.unwrap_or_default();
                let retryable = policy
                    .provider_retry_status_codes
                    .contains(&status.as_u16());
                last_error = Some(format_chat_completion_error(provider_name, status, &text));
                if retryable && attempt < attempts {
                    push_retry_event(
                        &mut retry_events,
                        attempt,
                        &provider_retry_status_cause(status.as_u16()),
                        &policy,
                    );
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
            Err(err) => {
                last_error = Some(err.to_string());
                if attempt < attempts {
                    push_retry_event(&mut retry_events, attempt, "transport_error", &policy);
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
        }
        break;
    }
    anyhow::bail!(last_error.unwrap_or_else(|| format!("{provider_name} request failed")))
}

fn push_retry_event(
    events: &mut Vec<Value>,
    attempt: u32,
    cause: &str,
    policy: &ReliabilityRequestPolicy,
) {
    events.push(provider_retry_metadata(attempt, cause, policy));
}

async fn retry_sleep(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay = provider_retry_delay_ms(policy, attempt);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

pub(super) fn chat_tools(request: &AgentInferenceRequest) -> (Vec<Value>, ToolNameMapper) {
    let mut tools = Vec::new();
    let mut tool_name_map = ToolNameMapper::default();
    for tool in &request.tools {
        let tool = tool.normalized_for_model(roder_api::ToolSchemaPolicy::warning());
        let api_name = tool_name_map.sanitize_and_register(&tool.name);
        tools.push(json!({
            "type": "function",
            "function": {
                "name": api_name,
                "description": tool.description,
                "parameters": tool.parameters,
            },
        }));
    }
    (tools, tool_name_map)
}

pub(super) fn chat_tool_choice(choice: &ToolChoice, tool_name_map: &ToolNameMapper) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::Any => json!("required"),
        ToolChoice::None => json!("none"),
        ToolChoice::Specific(name) => json!({
            "type": "function",
            "function": { "name": tool_name_map.api_name(name) },
        }),
    }
}

/// Build chat-completions `messages` from the transcript.
///
/// Longer tool rollouts (especially DeepSeek via OpenCode) require a strict shape:
/// consecutive parallel `ToolCall` items coalesce into ONE assistant `tool_calls`
/// message, immediately followed by one `role: tool` message per id. Orphan tool
/// results are dropped so the request stays valid after compaction/replay.
pub(super) fn chat_messages(
    request: &AgentInferenceRequest,
    tool_name_map: &ToolNameMapper,
) -> Vec<Value> {
    let mut messages = Vec::new();
    if let Some(system) = &request.instructions.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    if let Some(developer) = &request.instructions.developer {
        messages.push(json!({ "role": "system", "content": developer }));
    }

    let mut results_by_id: HashMap<&str, &str> = HashMap::new();
    for item in &request.transcript {
        if let TranscriptItem::ToolResult(result) = item {
            results_by_id.insert(result.id.as_str(), result.result.as_str());
        }
    }

    let mut pending_tool_calls: Vec<(String, Value)> = Vec::new();
    for item in &request.transcript {
        if let TranscriptItem::ToolCall(call) = item {
            pending_tool_calls.push((
                call.id.clone(),
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": {
                        "name": tool_name_map.api_name(&call.name),
                        "arguments": call.arguments,
                    },
                }),
            ));
            continue;
        }
        flush_pending_tool_calls(&mut messages, &mut pending_tool_calls, &results_by_id);
        match item {
            TranscriptItem::UserMessage(message) => {
                messages.push(json!({ "role": "user", "content": message.text }));
            }
            TranscriptItem::AssistantMessage(message) => {
                if !message.text.is_empty() {
                    messages.push(json!({ "role": "assistant", "content": message.text }));
                }
            }
            TranscriptItem::ToolResult(_) => {
                // Emitted with the coalesced assistant tool_calls message.
            }
            TranscriptItem::ContextCompaction(compaction) => {
                messages.push(json!({ "role": "system", "content": compaction.summary }));
            }
            TranscriptItem::ReasoningSummary(summary) => {
                messages.push(json!({ "role": "assistant", "content": summary.text }));
            }
            TranscriptItem::ToolCall(_)
            | TranscriptItem::FileChange(_)
            | TranscriptItem::Error(_)
            | TranscriptItem::ProviderMetadata(_) => {}
        }
    }
    flush_pending_tool_calls(&mut messages, &mut pending_tool_calls, &results_by_id);
    messages
}

fn flush_pending_tool_calls(
    messages: &mut Vec<Value>,
    pending: &mut Vec<(String, Value)>,
    results_by_id: &HashMap<&str, &str>,
) {
    if pending.is_empty() {
        return;
    }
    let tool_calls: Vec<Value> = pending.iter().map(|(_, call)| call.clone()).collect();
    messages.push(json!({
        "role": "assistant",
        "content": Value::Null,
        "tool_calls": tool_calls,
    }));
    for (id, _) in pending.drain(..) {
        let content = results_by_id
            .get(id.as_str())
            .copied()
            .unwrap_or(MISSING_TOOL_RESULT_PLACEHOLDER);
        messages.push(json!({
            "role": "tool",
            "tool_call_id": id,
            "content": content,
        }));
    }
}

pub(super) fn format_chat_completion_error(
    provider_name: &str,
    status: reqwest::StatusCode,
    body: &str,
) -> String {
    let trimmed = body.trim();
    let detail = parse_opencode_error_detail(trimmed).unwrap_or_else(|| {
        if trimmed.is_empty() {
            "empty response body".to_string()
        } else if trimmed.len() <= 512 {
            trimmed.to_string()
        } else {
            format!("{}…", &trimmed[..512])
        }
    });
    format!("{provider_name} Chat Completions error {status}: {detail}")
}

fn parse_opencode_error_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error").unwrap_or(&value);
    let message = error.get("message").and_then(Value::as_str).or_else(|| {
        value
            .pointer("/error/error/message")
            .and_then(Value::as_str)
    })?;
    let error_type = error
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/error/error/type").and_then(Value::as_str));
    Some(match error_type {
        Some(kind) if !kind.is_empty() => format!("{kind}: {message}"),
        _ => message.to_string(),
    })
}
