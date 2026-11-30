use std::sync::atomic::Ordering;

use futures::StreamExt;
use roder_api::inference::{
    CompletionMetadata, InferenceFailure, MessageDelta, TokenUsage, ToolCallCompleted,
    ToolCallDelta, ToolCallStarted,
};
use roder_api::reliability::provider_retry_metadata;
use serde_json::json;

use super::test_server::{
    spawn_counting_retry_server, spawn_gated_sse_server, spawn_lingering_sse_server,
    spawn_sse_retry_server, spawn_sse_server, spawn_sse_server_with_bodies,
    spawn_stalling_sse_server,
};
use super::*;

fn turn_request(url: &str, policy: ReliabilityRequestPolicy) -> AnthropicTurnRequest {
    AnthropicTurnRequest {
        client: roder_http_kit::shared_http_client().clone(),
        url: url.to_string(),
        api_key: "secret".to_string(),
        betas: Vec::new(),
        body: json!({}),
        policy,
    }
}

fn fast_policy(attempts: u32) -> ReliabilityRequestPolicy {
    ReliabilityRequestPolicy {
        provider_retry_max_attempts: attempts,
        provider_retry_initial_backoff_ms: 0,
        ..ReliabilityRequestPolicy::default()
    }
}

fn shell_tool() -> ToolSpec {
    ToolSpec {
        name: "shell".to_string(),
        description: "Run a shell command".to_string(),
        parameters: json!({ "type": "object", "properties": {} }),
    }
}

fn happy_path_sse_body() -> String {
    [
        r#"event: message_start
data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-6","stop_reason":null,"usage":{"input_tokens":2,"cache_creation_input_tokens":1,"cache_read_input_tokens":8,"output_tokens":1,"service_tier":"standard"}}}"#,
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"data: {"type":"ping"}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo "}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"world"}}"#,
        r#"data: {"type":"content_block_stop","index":0}"#,
        r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"shell","input":{}}}"#,
        r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":"}}"#,
        r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"ls\"}"}}"#,
        r#"data: {"type":"content_block_stop","index":1}"#,
        r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#,
        r#"data: {"type":"message_stop"}"#,
    ]
    .map(|frame| format!("{frame}\n\n"))
    .join("")
}

fn happy_path_expected_events() -> Vec<InferenceEvent> {
    vec![
        InferenceEvent::MessageDelta(MessageDelta {
            text: "Hel".to_string(),
            phase: None,
        }),
        InferenceEvent::MessageDelta(MessageDelta {
            text: "lo ".to_string(),
            phase: None,
        }),
        InferenceEvent::MessageDelta(MessageDelta {
            text: "world".to_string(),
            phase: None,
        }),
        InferenceEvent::ToolCallStarted(ToolCallStarted {
            id: "toolu_1".to_string(),
            name: "shell".to_string(),
        }),
        InferenceEvent::ToolCallDelta(ToolCallDelta {
            id: "toolu_1".to_string(),
            arguments_delta: r#"{"cmd":"#.to_string(),
        }),
        InferenceEvent::ToolCallDelta(ToolCallDelta {
            id: "toolu_1".to_string(),
            arguments_delta: r#""ls"}"#.to_string(),
        }),
        InferenceEvent::ToolCallCompleted(ToolCallCompleted {
            id: "toolu_1".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"cmd":"ls"}"#.to_string(),
        }),
        InferenceEvent::Usage(
            TokenUsage::new(11, 7, 18)
                .with_cached_prompt_tokens(8)
                .with_cache_creation_prompt_tokens(1)
                .with_service_tier(Some("standard".into())),
        ),
        InferenceEvent::ProviderMetadata(json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "claude-sonnet-4-6",
            "stop_reason": "tool_use",
            "stop_sequence": null,
            "content": [
                { "type": "text", "text": "Hello world" },
                { "type": "tool_use", "id": "toolu_1", "name": "shell", "input": { "cmd": "ls" } }
            ],
            "usage": {
                "input_tokens": 2,
                "cache_creation_input_tokens": 1,
                "cache_read_input_tokens": 8,
                "output_tokens": 7,
                "service_tier": "standard"
            }
        })),
        InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("tool_use".to_string()),
            provider_response_id: Some("msg_1".to_string()),
        }),
    ]
}

async fn collect_events(stream: InferenceEventStream) -> Vec<anyhow::Result<InferenceEvent>> {
    stream.collect::<Vec<_>>().await
}

#[tokio::test]
async fn streams_multi_frame_happy_path_incrementally() {
    let body = happy_path_sse_body();
    // Hold back everything after the first text delta until the test has
    // observed that delta, proving events flow before the response ends.
    let gate_at = body.find(r#""Hel"}}"#).unwrap() + r#""Hel"}}"#.len() + 2;
    let (gate_tx, gate_rx) = tokio::sync::oneshot::channel::<()>();
    let url = spawn_gated_sse_server(
        body.as_bytes()[..gate_at].to_vec(),
        body.as_bytes()[gate_at..].to_vec(),
        gate_rx,
    )
    .await;

    let mut stream = start_anthropic_stream(
        turn_request(&url, ReliabilityRequestPolicy::default()),
        vec![shell_tool()],
    )
    .await
    .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(
        first,
        InferenceEvent::MessageDelta(MessageDelta {
            text: "Hel".to_string(),
            phase: None,
        })
    );
    gate_tx.send(()).unwrap();

    let mut events = vec![first];
    while let Some(event) = stream.next().await {
        events.push(event.unwrap());
    }
    assert_eq!(events, happy_path_expected_events());
    let text_deltas = events
        .iter()
        .filter(|event| matches!(event, InferenceEvent::MessageDelta(_)))
        .count();
    assert!(
        text_deltas >= 3,
        "expected >=3 text deltas, got {text_deltas}"
    );
}

#[tokio::test]
async fn reassembles_frames_and_multibyte_utf8_split_across_tcp_writes() {
    let body = [
        r#"data: {"type":"message_start","message":{"id":"msg_2","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#,
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"héllo "}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"🦀 wörld"}}"#,
        r#"data: {"type":"content_block_stop","index":0}"#,
        r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}"#,
        r#"data: {"type":"message_stop"}"#,
    ]
    .map(|frame| format!("{frame}\r\n\r\n"))
    .join("");
    // Split mid-frame AND mid-crab (4-byte scalar) across TCP writes.
    let split = body.find("🦀").unwrap() + 2;
    let url = spawn_sse_server(vec![
        body.as_bytes()[..split].to_vec(),
        body.as_bytes()[split..].to_vec(),
    ])
    .await;

    let stream = start_anthropic_stream(
        turn_request(&url, ReliabilityRequestPolicy::default()),
        Vec::new(),
    )
    .await
    .unwrap();
    let events = collect_events(stream).await;

    let text = events
        .iter()
        .filter_map(|event| match event {
            Ok(InferenceEvent::MessageDelta(delta)) => Some(delta.text.as_str()),
            _ => None,
        })
        .collect::<String>();
    assert_eq!(text, "héllo 🦀 wörld");
    assert!(matches!(
        events.last(),
        Some(Ok(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some(reason),
            ..
        }))) if reason == "end_turn"
    ));
}

#[tokio::test]
async fn mid_stream_error_frame_yields_terminal_failed_event() {
    let body = [
        r#"data: {"type":"message_start","message":{"id":"msg_3","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#,
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"partial"}}"#,
        r#"event: error
data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    ]
    .map(|frame| format!("{frame}\n\n"))
    .join("");
    let url = spawn_sse_server(vec![body.into_bytes()]).await;

    let stream = start_anthropic_stream(
        turn_request(&url, ReliabilityRequestPolicy::default()),
        Vec::new(),
    )
    .await
    .unwrap();
    let events = collect_events(stream).await;

    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0].as_ref().unwrap(),
        &InferenceEvent::MessageDelta(MessageDelta {
            text: "partial".to_string(),
            phase: None,
        })
    );
    // After content has streamed a retry would duplicate it, so the error
    // frame surfaces as a terminal Failed event instead.
    assert_eq!(
        events[1].as_ref().unwrap(),
        &InferenceEvent::Failed(InferenceFailure {
            message: "Anthropic stream error (overloaded_error): Overloaded".to_string(),
        })
    );
}

#[tokio::test]
async fn error_frame_before_content_retries_then_streams() {
    let error_body = "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
    let url =
        spawn_sse_server_with_bodies(vec![error_body.to_string(), happy_path_sse_body()]).await;
    let policy = fast_policy(2);

    let stream = start_anthropic_stream(turn_request(&url, policy.clone()), vec![shell_tool()])
        .await
        .unwrap();
    let events = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect::<Vec<_>>();

    let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
        1,
        "stream_error",
        &policy,
    ))];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);
}

#[tokio::test]
async fn error_frame_before_content_with_exhausted_budget_yields_failed() {
    let error_body = "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
    let url = spawn_sse_server_with_bodies(vec![error_body.to_string()]).await;

    let stream = start_anthropic_stream(turn_request(&url, fast_policy(1)), Vec::new())
        .await
        .unwrap();
    let events = collect_events(stream).await;

    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].as_ref().unwrap(),
        &InferenceEvent::Failed(InferenceFailure {
            message: "Anthropic stream error (overloaded_error): Overloaded".to_string(),
        })
    );
}

#[tokio::test]
async fn empty_body_retries_then_streams() {
    let url = spawn_sse_server_with_bodies(vec![String::new(), happy_path_sse_body()]).await;
    let policy = fast_policy(2);

    let stream = start_anthropic_stream(turn_request(&url, policy.clone()), vec![shell_tool()])
        .await
        .unwrap();
    let events = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect::<Vec<_>>();

    let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
        1,
        "empty_provider_body",
        &policy,
    ))];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);
}

#[tokio::test]
async fn empty_body_does_not_retry_when_policy_disables_it() {
    let url = spawn_sse_server_with_bodies(vec![String::new(), happy_path_sse_body()]).await;
    let policy = ReliabilityRequestPolicy {
        retry_empty_provider_body: false,
        ..fast_policy(3)
    };

    let stream = start_anthropic_stream(turn_request(&url, policy), Vec::new())
        .await
        .unwrap();
    let events = collect_events(stream).await;

    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].as_ref().unwrap_err().to_string(),
        "Anthropic stream closed before message_stop"
    );
}

#[tokio::test]
async fn truncation_before_first_event_retries_then_streams() {
    // message_start parses but emits nothing; the stream then dies before
    // any user-visible event, so a retry is duplicate-safe.
    let truncated = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_5\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n";
    let url =
        spawn_sse_server_with_bodies(vec![truncated.to_string(), happy_path_sse_body()]).await;
    let policy = fast_policy(2);

    let stream = start_anthropic_stream(turn_request(&url, policy.clone()), vec![shell_tool()])
        .await
        .unwrap();
    let events = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect::<Vec<_>>();

    let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
        1,
        "stream_closed_before_first_event",
        &policy,
    ))];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);
}

#[tokio::test]
async fn truncation_after_content_surfaces_retryable_stream_error() {
    let body = [
        r#"data: {"type":"message_start","message":{"id":"msg_4","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#,
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"cut"}}"#,
    ]
    .map(|frame| format!("{frame}\n\n"))
    .join("");
    let url = spawn_sse_server(vec![body.into_bytes()]).await;

    let stream = start_anthropic_stream(
        turn_request(&url, ReliabilityRequestPolicy::default()),
        Vec::new(),
    )
    .await
    .unwrap();
    let events = collect_events(stream).await;

    let error = events.last().unwrap().as_ref().unwrap_err().to_string();
    // Phrase recognized by roder-core's provider_stream_retry_cause.
    assert_eq!(error, "Anthropic stream closed before message_stop");
}

#[tokio::test]
async fn completed_turn_ends_without_waiting_for_connection_close() {
    let url = spawn_lingering_sse_server(happy_path_sse_body()).await;

    let stream = start_anthropic_stream(
        turn_request(&url, ReliabilityRequestPolicy::default()),
        vec![shell_tool()],
    )
    .await
    .unwrap();
    let events = tokio::time::timeout(Duration::from_secs(5), collect_events(stream))
        .await
        .expect("stream should complete at message_stop without server close");

    assert!(matches!(
        events.last(),
        Some(Ok(InferenceEvent::Completed(_)))
    ));
}

#[tokio::test]
async fn stalled_stream_errors_after_read_timeout() {
    let truncated = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_6\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n";
    let url = spawn_stalling_sse_server(truncated.to_string()).await;
    let turn = AnthropicTurnRequest {
        client: reqwest::Client::builder()
            .read_timeout(Duration::from_millis(200))
            .build()
            .unwrap(),
        url,
        api_key: "secret".to_string(),
        betas: Vec::new(),
        body: json!({}),
        policy: fast_policy(1),
    };

    let stream = start_anthropic_stream(turn, Vec::new()).await.unwrap();
    let events = tokio::time::timeout(Duration::from_secs(5), collect_events(stream))
        .await
        .expect("read timeout should end the stalled stream");

    assert!(events.last().unwrap().is_err());
}

#[tokio::test]
async fn retry_recovers_after_retryable_status_then_streams() {
    let url = spawn_sse_retry_server(429, r#"{"error":"busy"}"#, happy_path_sse_body()).await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_status_codes: vec![429],
        ..fast_policy(2)
    };

    let stream = start_anthropic_stream(turn_request(&url, policy.clone()), vec![shell_tool()])
        .await
        .unwrap();
    let events = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect::<Vec<_>>();

    let retry_metadata = provider_retry_metadata(1, "status_429", &policy);
    assert_eq!(retry_metadata["kind"], "reliability_retry_attempt");
    assert_eq!(retry_metadata["cause"], "status_429");
    let mut expected = vec![InferenceEvent::ProviderMetadata(retry_metadata)];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);
}

#[tokio::test]
async fn retry_non_retryable_status_fails_once() {
    let (url, request_count) = spawn_counting_retry_server(vec![
        (400, r#"{"error":"bad request"}"#),
        (
            200,
            r#"{"id":"msg_1","content":[{"type":"text","text":"should-not-run"}]}"#,
        ),
    ])
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_status_codes: vec![429],
        ..fast_policy(3)
    };

    let err = match start_anthropic_stream(turn_request(&url, policy), Vec::new()).await {
        Ok(_) => panic!("expected the non-retryable status to fail the request"),
        Err(err) => err,
    };

    assert!(err.to_string().contains("Anthropic error 400"));
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
}
