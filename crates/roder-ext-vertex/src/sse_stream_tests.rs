use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use roder_api::inference::{
    CompletionMetadata, InferenceEvent, InferenceEventStream, InferenceFailure, MessageDelta,
    ReasoningDelta, TokenUsage, ToolCallCompleted,
};
use roder_api::reliability::{ReliabilityRequestPolicy, provider_retry_metadata};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{VertexTurnRequest, start_vertex_stream};

const SSE_HEAD: &[u8] =
    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";

fn turn_request(url: &str, policy: ReliabilityRequestPolicy) -> VertexTurnRequest {
    VertexTurnRequest {
        client: roder_http_kit::shared_http_client().clone(),
        url: url.to_string(),
        access_token: "test-token".to_string(),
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

fn happy_path_sse_body() -> String {
    [
        r#"data: {"responseId":"resp_1","modelVersion":"gemini-3.5-flash","candidates":[{"content":{"role":"model","parts":[{"text":"deciding what to run","thought":true}]}}]}"#,
        r#"data: {"candidates":[{"content":{"parts":[{"text":"Hel"}]}}]}"#,
        r#"data: {"candidates":[{"content":{"parts":[{"text":"lo "}]}}]}"#,
        r#"data: {"candidates":[{"content":{"parts":[{"text":"world"}]}}]}"#,
        r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"id":"call_1","name":"shell","args":{"cmd":"ls"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":11,"candidatesTokenCount":7,"totalTokenCount":18,"cachedContentTokenCount":8}}"#,
    ]
    .map(|frame| format!("{frame}\n\n"))
    .join("")
}

fn happy_path_expected_events() -> Vec<InferenceEvent> {
    vec![
        InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: "deciding what to run".to_string(),
        }),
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
        InferenceEvent::ToolCallCompleted(ToolCallCompleted {
            id: "call_1".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"cmd":"ls"}"#.to_string(),
        }),
        InferenceEvent::Usage(TokenUsage::new(11, 7, 18).with_cached_prompt_tokens(8)),
        InferenceEvent::ProviderMetadata(json!({
            "candidates": [{
                "content": { "role": "model", "parts": [
                    { "text": "deciding what to run", "thought": true },
                    { "text": "Hel" },
                    { "text": "lo " },
                    { "text": "world" },
                    { "functionCall": { "id": "call_1", "name": "shell", "args": { "cmd": "ls" } } }
                ] },
                "finishReason": "STOP"
            }],
            "responseId": "resp_1",
            "modelVersion": "gemini-3.5-flash",
            "usageMetadata": {
                "promptTokenCount": 11,
                "candidatesTokenCount": 7,
                "totalTokenCount": 18,
                "cachedContentTokenCount": 8
            }
        })),
        InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("tool_use".to_string()),
            provider_response_id: Some("resp_1".to_string()),
        }),
    ]
}

async fn collect_events(stream: InferenceEventStream) -> Vec<anyhow::Result<InferenceEvent>> {
    stream.collect::<Vec<_>>().await
}

fn vertex_url(addr: std::net::SocketAddr) -> String {
    format!(
        "http://{addr}/v1/projects/p/locations/l/publishers/google/models/m:streamGenerateContent?alt=sse"
    )
}

enum FakeResponse {
    SseBodies(Vec<Vec<u8>>),
    Http(u16, String),
    StallAfter(Vec<u8>),
}

async fn spawn_server(
    responses: Vec<FakeResponse>,
) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let captured = Arc::new(Mutex::new(Vec::new()));
    let c = count.clone();
    let reqs = captured.clone();
    tokio::spawn(async move {
        for resp in responses {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            c.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0_u8; 16384];
            let n = stream.read(&mut buf).await.unwrap();
            reqs.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buf[..n]).into_owned());
            match resp {
                FakeResponse::SseBodies(chunks) => {
                    stream.write_all(SSE_HEAD).await.unwrap();
                    for chunk in chunks {
                        stream.write_all(&chunk).await.unwrap();
                        stream.flush().await.unwrap();
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                }
                FakeResponse::Http(status, body) => {
                    let reason = if status == 200 { "OK" } else { "Error" };
                    let raw = format!(
                        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(raw.as_bytes()).await.unwrap();
                }
                FakeResponse::StallAfter(first) => {
                    stream.write_all(SSE_HEAD).await.unwrap();
                    stream.write_all(&first).await.unwrap();
                    stream.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            }
        }
    });
    (vertex_url(addr), count, captured)
}

#[tokio::test]
async fn streams_multi_frame_happy_path_incrementally() {
    let body = happy_path_sse_body();
    let gate_at = body.find(r#""Hel"}"#).unwrap() + r#""Hel"}"#.len();
    let gate_at = body[gate_at..].find("\n\n").unwrap() + gate_at + 2;
    let (gate_tx, gate_rx) = tokio::sync::oneshot::channel::<()>();
    let first = body.as_bytes()[..gate_at].to_vec();
    let rest = body.as_bytes()[gate_at..].to_vec();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = vertex_url(listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 16384];
        let _ = stream.read(&mut buf).await.unwrap();
        stream.write_all(SSE_HEAD).await.unwrap();
        stream.write_all(&first).await.unwrap();
        stream.flush().await.unwrap();
        gate_rx.await.unwrap();
        stream.write_all(&rest).await.unwrap();
    });

    let mut stream = start_vertex_stream(turn_request(&url, ReliabilityRequestPolicy::default()))
        .await
        .unwrap();
    let mut events = Vec::new();
    loop {
        let event = stream.next().await.unwrap().unwrap();
        let hit = matches!(&event, InferenceEvent::MessageDelta(d) if d.text == "Hel");
        events.push(event);
        if hit {
            break;
        }
    }
    gate_tx.send(()).unwrap();
    while let Some(event) = stream.next().await {
        events.push(event.unwrap());
    }
    assert_eq!(events, happy_path_expected_events());
}

#[tokio::test]
async fn reassembles_frames_and_multibyte_utf8_split_across_tcp_writes() {
    let body = [
        r#"data: {"candidates":[{"content":{"parts":[{"text":"héllo "}]}}]}"#,
        r#"data: {"candidates":[{"content":{"parts":[{"text":"🦀 wörld"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":4,"totalTokenCount":5}}"#,
    ]
    .map(|frame| format!("{frame}\r\n\r\n"))
    .join("");
    let split = body.find("🦀").unwrap() + 2;
    let (url, _, _) = spawn_server(vec![FakeResponse::SseBodies(vec![
        body.as_bytes()[..split].to_vec(),
        body.as_bytes()[split..].to_vec(),
    ])])
    .await;

    let stream = start_vertex_stream(turn_request(&url, ReliabilityRequestPolicy::default()))
        .await
        .unwrap();
    let events = collect_events(stream).await;
    let text = events
        .iter()
        .filter_map(|e| match e {
            Ok(InferenceEvent::MessageDelta(d)) => Some(d.text.as_str()),
            _ => None,
        })
        .collect::<String>();
    assert_eq!(text, "héllo 🦀 wörld");
    assert!(matches!(
        events.last(),
        Some(Ok(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some(reason),
            ..
        }))) if reason == "stop"
    ));
}

#[tokio::test]
async fn mid_stream_error_payload_yields_terminal_failed_event() {
    let body = [
        r#"data: {"candidates":[{"content":{"parts":[{"text":"partial"}]}}]}"#,
        r#"data: {"error":{"code":529,"status":"UNAVAILABLE","message":"Overloaded"}}"#,
    ]
    .map(|frame| format!("{frame}\n\n"))
    .join("");
    let (url, _, _) = spawn_server(vec![FakeResponse::SseBodies(vec![body.into_bytes()])]).await;

    let stream = start_vertex_stream(turn_request(&url, ReliabilityRequestPolicy::default()))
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
    assert_eq!(
        events[1].as_ref().unwrap(),
        &InferenceEvent::Failed(InferenceFailure {
            message: "Vertex AI stream error (UNAVAILABLE): Overloaded".to_string(),
        })
    );
}

#[tokio::test]
async fn prompt_block_fails_without_retrying_or_burning_budget() {
    let block_body = "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\n\n";
    let (url, request_count, _) = spawn_server(vec![
        FakeResponse::SseBodies(vec![block_body.as_bytes().to_vec()]),
        FakeResponse::SseBodies(vec![happy_path_sse_body().into_bytes()]),
    ])
    .await;

    let stream = start_vertex_stream(turn_request(&url, fast_policy(3)))
        .await
        .unwrap();
    let events = collect_events(stream).await;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].as_ref().unwrap(),
        &InferenceEvent::Failed(InferenceFailure {
            message: "Vertex AI blocked the prompt (SAFETY)".to_string(),
        })
    );
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn error_payload_before_content_retries_then_streams() {
    let error_body =
        "data: {\"error\":{\"status\":\"UNAVAILABLE\",\"message\":\"Overloaded\"}}\n\n";
    let (url, _, _) = spawn_server(vec![
        FakeResponse::SseBodies(vec![error_body.as_bytes().to_vec()]),
        FakeResponse::SseBodies(vec![happy_path_sse_body().into_bytes()]),
    ])
    .await;
    let policy = fast_policy(2);

    let stream = start_vertex_stream(turn_request(&url, policy.clone()))
        .await
        .unwrap();
    let events: Vec<_> = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
        1,
        "stream_error",
        &policy,
    ))];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);
}

#[tokio::test]
async fn error_payload_before_content_with_exhausted_budget_yields_failed() {
    let error_body =
        "data: {\"error\":{\"status\":\"UNAVAILABLE\",\"message\":\"Overloaded\"}}\n\n";
    let (url, _, _) = spawn_server(vec![FakeResponse::SseBodies(vec![
        error_body.as_bytes().to_vec(),
    ])])
    .await;

    let stream = start_vertex_stream(turn_request(&url, fast_policy(1)))
        .await
        .unwrap();
    let events = collect_events(stream).await;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].as_ref().unwrap(),
        &InferenceEvent::Failed(InferenceFailure {
            message: "Vertex AI stream error (UNAVAILABLE): Overloaded".to_string(),
        })
    );
}

#[tokio::test]
async fn empty_body_and_early_truncation_retry_then_stream() {
    for (first_body, expected_cause) in [
        ("", "empty_provider_body"),
        (
            "data: {\"candidates\":[{\"content\":{\"parts\":[]}}]}\n\n",
            "stream_closed_before_first_event",
        ),
    ] {
        let (url, _, _) = spawn_server(vec![
            FakeResponse::SseBodies(vec![first_body.as_bytes().to_vec()]),
            FakeResponse::SseBodies(vec![happy_path_sse_body().into_bytes()]),
        ])
        .await;
        let policy = fast_policy(2);

        let stream = start_vertex_stream(turn_request(&url, policy.clone()))
            .await
            .unwrap();
        let events: Vec<_> = collect_events(stream)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
            1,
            expected_cause,
            &policy,
        ))];
        expected.extend(happy_path_expected_events());
        assert_eq!(events, expected);
    }
}

#[tokio::test]
async fn truncation_after_content_surfaces_stream_error() {
    let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"cut\"}]}}]}\n\n";
    let (url, _, _) = spawn_server(vec![FakeResponse::SseBodies(vec![
        body.as_bytes().to_vec(),
    ])])
    .await;

    let stream = start_vertex_stream(turn_request(&url, ReliabilityRequestPolicy::default()))
        .await
        .unwrap();
    let events = collect_events(stream).await;
    assert_eq!(
        events.last().unwrap().as_ref().unwrap_err().to_string(),
        "Vertex AI stream closed before finishReason"
    );
}

#[tokio::test]
async fn stalled_stream_errors_after_read_timeout() {
    let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n";
    let (url, _, _) = spawn_server(vec![FakeResponse::StallAfter(body.as_bytes().to_vec())]).await;
    let client = reqwest::Client::builder()
        .read_timeout(Duration::from_millis(200))
        .build()
        .unwrap();
    let turn = VertexTurnRequest {
        client,
        url,
        access_token: "test-token".to_string(),
        body: json!({}),
        policy: ReliabilityRequestPolicy::default(),
    };

    let stream = start_vertex_stream(turn).await.unwrap();
    let events = tokio::time::timeout(Duration::from_secs(5), collect_events(stream))
        .await
        .expect("read timeout must end the stalled stream");
    assert!(events.last().unwrap().is_err());
}

#[tokio::test]
async fn retry_recovers_after_retryable_status_and_fails_once_on_non_retryable() {
    let (url, _, _) = spawn_server(vec![
        FakeResponse::Http(429, r#"{"error":"busy"}"#.to_string()),
        FakeResponse::SseBodies(vec![happy_path_sse_body().into_bytes()]),
    ])
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_status_codes: vec![429],
        ..fast_policy(2)
    };
    let stream = start_vertex_stream(turn_request(&url, policy.clone()))
        .await
        .unwrap();
    let events: Vec<_> = collect_events(stream)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    let mut expected = vec![InferenceEvent::ProviderMetadata(provider_retry_metadata(
        1,
        "status_429",
        &policy,
    ))];
    expected.extend(happy_path_expected_events());
    assert_eq!(events, expected);

    let (url, request_count, requests) = spawn_server(vec![
        FakeResponse::Http(400, r#"{"error":"bad request"}"#.to_string()),
        FakeResponse::Http(200, r#"{"should":"not run"}"#.to_string()),
    ])
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_status_codes: vec![429],
        ..fast_policy(3)
    };
    let err = match start_vertex_stream(turn_request(&url, policy)).await {
        Ok(_) => panic!("expected the non-retryable status to fail the request"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("Vertex AI error 400"));
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
    let first_request = requests.lock().unwrap().first().cloned().unwrap();
    assert!(
        first_request.contains("authorization: Bearer test-token")
            || first_request.contains("Authorization: Bearer test-token"),
        "{first_request}"
    );
}
