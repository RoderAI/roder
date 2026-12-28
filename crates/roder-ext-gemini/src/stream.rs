use std::time::Duration;

use futures::StreamExt;
use roder_api::inference::{
    CompletionMetadata, InferenceEvent, InferenceFailure, MessageDelta, ReasoningDelta, TokenUsage,
    ToolCallCompleted,
};
use roder_api::reliability::{
    ReliabilityRequestPolicy, provider_retry_delay_ms, provider_retry_metadata,
    provider_retry_status_cause,
};
use roder_api::sse::{SseDecoder, SseFrame};
use serde_json::Value;

pub(crate) async fn handle_gemini_stream(
    url: String,
    api_key: String,
    body: Value,
    policy: Option<ReliabilityRequestPolicy>,
    tx: tokio::sync::mpsc::UnboundedSender<anyhow::Result<InferenceEvent>>,
) -> anyhow::Result<()> {
    let policy = policy.unwrap_or_default();
    let attempts = policy.provider_retry_max_attempts.max(1);
    let client = roder_http_kit::shared_http_client();
    let mut last_error = None;
    let mut retry_events = Vec::new();

    let mut response_opt = None;
    for attempt in 1..=attempts {
        let response = client
            .post(&url)
            // A header keeps the key out of URLs, and so out of error text.
            .header("x-goog-api-key", &api_key)
            .json(&body).send().await;
        match response {
            Ok(res) if res.status().is_success() => {
                response_opt = Some(res);
                break;
            }
            Ok(res) => {
                let status = res.status();
                let text = res.text().await.unwrap_or_default();
                let retryable = policy
                    .provider_retry_status_codes
                    .contains(&status.as_u16());
                last_error = Some(format!("Gemini error {status}: {text}"));
                if retryable && attempt < attempts {
                    retry_events.push(provider_retry_metadata(
                        attempt,
                        &provider_retry_status_cause(status.as_u16()),
                        &policy,
                    ));
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
            Err(err) => {
                last_error = Some(err.to_string());
                if attempt < attempts {
                    retry_events.push(provider_retry_metadata(attempt, "transport_error", &policy));
                    retry_sleep(&policy, attempt).await;
                    continue;
                }
            }
        }
        break;
    }

    let response = match response_opt {
        Some(res) => res,
        None => {
            anyhow::bail!(
                last_error.unwrap_or_else(|| "Gemini stream connection failed".to_string())
            )
        }
    };

    for retry_event in retry_events {
        let _ = tx.send(Ok(InferenceEvent::ProviderMetadata(retry_event)));
    }

    let mut stream = response.bytes_stream();
    let mut decoder = SseDecoder::new();
    let mut last_response_id: Option<String> = None;
    let mut last_finish_reason: Option<String> = None;

    while let Some(chunk_result) = stream.next().await {
        let chunk = chunk_result?;
        for frame in decoder.push(&chunk) {
            if !process_sse_frame(&frame, &mut last_response_id, &mut last_finish_reason, &tx) {
                return Ok(());
            }
        }
    }

    if let Some(frame) = decoder.finish()
        && !process_sse_frame(&frame, &mut last_response_id, &mut last_finish_reason, &tx)
    {
        return Ok(());
    }

    let _ = tx.send(Ok(InferenceEvent::Completed(CompletionMetadata {
        stop_reason: last_finish_reason,
        provider_response_id: last_response_id,
    })));

    Ok(())
}

/// Returns false once the turn has failed and the stream is over.
fn process_sse_frame(
    frame: &SseFrame,
    last_response_id: &mut Option<String>,
    last_finish_reason: &mut Option<String>,
    tx: &tokio::sync::mpsc::UnboundedSender<anyhow::Result<InferenceEvent>>,
) -> bool {
    let data_trimmed = frame.data.trim();
    if data_trimmed.is_empty() || frame.is_done() {
        return true;
    }
    let Ok(value) = serde_json::from_str::<Value>(data_trimmed) else {
        return true;
    };
    if let Some(message) = stream_failure(&value) {
        let _ = tx.send(Ok(InferenceEvent::Failed(InferenceFailure { message })));
        return false;
    }
    if let Some(id) = value.get("responseId").and_then(Value::as_str) {
        *last_response_id = Some(id.to_string());
    }
    if let Some(reason) = value
        .pointer("/candidates/0/finishReason")
        .and_then(Value::as_str)
    {
        *last_finish_reason = Some(reason.to_string());
    }

    let text = extract_candidate_text(&value);
    let thinking = extract_candidate_thinking(&value);
    if !thinking.is_empty() {
        let _ = tx.send(Ok(InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: thinking,
        })));
    }
    if !text.is_empty() {
        let _ = tx.send(Ok(InferenceEvent::MessageDelta(MessageDelta {
            text,
            phase: None,
        })));
    }
    for call in extract_tool_calls(&value) {
        let _ = tx.send(Ok(InferenceEvent::ToolCallCompleted(call)));
    }
    if let Some(usage) = extract_usage(&value) {
        let _ = tx.send(Ok(InferenceEvent::Usage(usage)));
    }
    let _ = tx.send(Ok(InferenceEvent::ProviderMetadata(value)));
    true
}

/// An error sent mid-stream, or a prompt Google refused. Neither has any
/// output, so without this the turn would end with nothing.
fn stream_failure(value: &Value) -> Option<String> {
    if let Some(error) = value.get("error") {
        let field = |name| error.get(name).and_then(Value::as_str).unwrap_or("unknown");
        return Some(format!(
            "Gemini stream error ({}): {}",
            field("status"),
            field("message")
        ));
    }
    let reason = value.pointer("/promptFeedback/blockReason")?.as_str()?;
    Some(format!("Gemini blocked the prompt ({reason})"))
}

async fn retry_sleep(policy: &ReliabilityRequestPolicy, attempt: u32) {
    let delay = provider_retry_delay_ms(policy, attempt);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

pub(crate) fn extract_candidate_text(value: &Value) -> String {
    value
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|items| items.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(|parts| parts.as_array())
        .map(|parts| {
            parts
                .iter()
                // Skip parts that are marked as thought/reasoning
                .filter(|part| {
                    let is_thought = part
                        .get("thought")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    !is_thought && part.get("thought").and_then(|v| v.as_str()).is_none()
                })
                .filter_map(|part| part.get("text").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

pub(crate) fn extract_candidate_thinking(value: &Value) -> String {
    value
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|items| items.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(|parts| parts.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    if let Some(thought_val) = part.get("thought") {
                        if thought_val.as_bool().unwrap_or(false) {
                            return part.get("text").and_then(|v| v.as_str());
                        }
                        if let Some(thought_str) = thought_val.as_str() {
                            return Some(thought_str);
                        }
                    }
                    None
                })
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

pub(crate) fn extract_tool_calls(value: &Value) -> Vec<ToolCallCompleted> {
    value
        .pointer("/candidates/0/content/parts")
        .and_then(|v| v.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("functionCall"))
                .filter_map(|call| {
                    let id = call
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let name = call.get("name").and_then(|v| v.as_str())?.to_string();
                    let arguments = call
                        .get("args")
                        .map(|args| args.to_string())
                        .unwrap_or_else(|| "{}".to_string());
                    Some(ToolCallCompleted {
                        id,
                        name,
                        arguments,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn extract_usage(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usageMetadata")?;
    // `candidatesTokenCount` leaves out thinking, which is billed as output.
    let thinking = number_to_u32(usage.get("thoughtsTokenCount")).unwrap_or_default();
    let answer = number_to_u32(usage.get("candidatesTokenCount")).unwrap_or_default();
    Some(
        TokenUsage::new(
            number_to_u32(usage.get("promptTokenCount")).unwrap_or_default(),
            answer.saturating_add(thinking),
            number_to_u32(usage.get("totalTokenCount")).unwrap_or_default(),
        )
        .with_cached_prompt_tokens(
            number_to_u32(usage.get("cachedContentTokenCount")).unwrap_or_default(),
        )
        .with_reasoning_tokens(thinking),
    )
}

fn number_to_u32(value: Option<&Value>) -> Option<u32> {
    value?.as_u64().and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn extracts_gemini_text_tool_calls_usage_and_metadata() {
        let value = json!({
            "responseId": "resp_123",
            "candidates": [{
                "finishReason": "STOP",
                "content": { "parts": [
                    { "text": "hello" },
                    { "functionCall": { "id": "call_2", "name": "shell", "args": { "cmd": "ls" } } },
                    { "text": " world" }
                ] }
            }],
            "usageMetadata": {
                "promptTokenCount": 10,
                "candidatesTokenCount": 3,
                "thoughtsTokenCount": 5,
                "totalTokenCount": 18,
                "cachedContentTokenCount": 9
            }
        });
        assert_eq!(extract_candidate_text(&value), "hello world");
        assert_eq!(
            extract_tool_calls(&value),
            vec![ToolCallCompleted {
                id: "call_2".to_string(),
                name: "shell".to_string(),
                arguments: r#"{"cmd":"ls"}"#.to_string(),
            }]
        );
        assert_eq!(
            extract_usage(&value),
            Some(
                TokenUsage::new(10, 8, 18)
                    .with_cached_prompt_tokens(9)
                    .with_reasoning_tokens(5)
            )
        );
    }

    #[test]
    fn extracts_gemini_thinking_blocks_separately_from_text() {
        let val_a = json!({
            "candidates": [{
                "content": { "parts": [
                    { "thought": "I should search for files." },
                    { "text": "I will search now." }
                ] }
            }]
        });
        assert_eq!(extract_candidate_text(&val_a), "I will search now.");
        assert_eq!(
            extract_candidate_thinking(&val_a),
            "I should search for files."
        );

        let val_b = json!({
            "candidates": [{
                "content": { "parts": [
                    { "text": "Analyzing repo structure...", "thought": true },
                    { "text": "Let's use the glob tool." }
                ] }
            }]
        });
        assert_eq!(extract_candidate_text(&val_b), "Let's use the glob tool.");
        assert_eq!(
            extract_candidate_thinking(&val_b),
            "Analyzing repo structure..."
        );
    }

    #[tokio::test]
    async fn stream_retries_retryable_status_and_emits_events() {
        let sse_body = "data: {\"responseId\":\"resp_1\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"ok\"}]}}]}\n\n";
        let url = spawn_retry_server(vec![(429, "busy"), (200, sse_body)]).await;
        let policy = ReliabilityRequestPolicy {
            provider_retry_max_attempts: 2,
            provider_retry_initial_backoff_ms: 0,
            provider_retry_status_codes: vec![429],
            ..ReliabilityRequestPolicy::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        handle_gemini_stream(url, "secret".to_string(), json!({}), Some(policy), tx)
            .await
            .unwrap();

        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event.unwrap());
        }
        assert!(matches!(
            events.first(),
            Some(InferenceEvent::ProviderMetadata(meta)) if meta["kind"] == "reliability_retry_attempt"
        ));
        assert!(events.contains(&InferenceEvent::MessageDelta(MessageDelta {
            text: "ok".to_string(),
            phase: None,
        })));
        assert!(matches!(
            events.last(),
            Some(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some(reason),
                provider_response_id: Some(id),
            })) if reason == "STOP" && id == "resp_1"
        ));
    }

    #[tokio::test]
    async fn blocked_prompts_and_stream_errors_fail_the_turn() {
        for (body, message) in [
            (
                "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\n\n",
                "Gemini blocked the prompt (SAFETY)",
            ),
            (
                "data: {\"error\":{\"status\":\"UNAVAILABLE\",\"message\":\"overloaded\"}}\n\n",
                "Gemini stream error (UNAVAILABLE): overloaded",
            ),
        ] {
            let url = spawn_retry_server(vec![(200, body)]).await;
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            handle_gemini_stream(url, "secret".to_string(), json!({}), None, tx)
                .await
                .unwrap();
            let mut events = Vec::new();
            while let Ok(event) = rx.try_recv() {
                events.push(event.unwrap());
            }
            assert_eq!(
                events,
                vec![InferenceEvent::Failed(InferenceFailure {
                    message: message.to_string(),
                })]
            );
        }
    }

    async fn spawn_retry_server(responses: Vec<(u16, &'static str)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0_u8; 4096];
                let read = stream.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..read]);
                assert!(request.contains("x-goog-api-key: secret"), "{request}");
                assert!(!request.contains("key=secret"), "{request}");
                let reason = if status == 200 { "OK" } else { "Retry" };
                let content_type = if status == 200 {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\ncontent-type: {content_type}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        format!("http://{addr}/v1beta/models/test:streamGenerateContent?alt=sse")
    }
}
