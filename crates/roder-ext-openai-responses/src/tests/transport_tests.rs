use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use roder_api::catalog::{PROVIDER_OPENROUTER, PROVIDER_XAI};
use roder_api::inference::{
    InferenceEngine, InferenceEvent, InferenceTurnContext, ModelSelection, ToolSearchConfig,
};
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_api::tool_schema::ToolNameMapper;
use roder_api::tool_search_catalog::ToolSearchCatalog;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::client_search::ClientToolSearchContext;
use crate::engine::OpenAiResponsesEngine;
use crate::openrouter_routing::OpenRouterRouting;
use crate::response_stream::stream_responses_sse_with_client_tool_search;
use crate::response_transport::{send_responses_request, send_responses_request_with_idle_timeout};

#[tokio::test]
async fn retry_recovers_responses_request_after_retryable_status() {
    let base_url = super::spawn_models_server(vec![
        ("/responses", 429, r#"{"error":"busy"}"#),
        (
            "/responses",
            200,
            "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
        ),
    ])
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_max_attempts: 2,
        provider_retry_initial_backoff_ms: 0,
        provider_retry_status_codes: vec![429],
        ..ReliabilityRequestPolicy::default()
    };

    let response = send_responses_request(
        &base_url,
        "secret",
        &[],
        None,
        &json!({ "model": "gpt-5.5" }),
        Some(&policy),
    )
    .await
    .unwrap();

    assert!(response.response.status().is_success());
    assert_eq!(
        response.retry_events[0]["kind"],
        "reliability_retry_attempt"
    );
}

#[tokio::test]
async fn client_executed_tool_search_continues_the_turn_with_search_output() {
    const FIRST_SSE: &str = "data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"ts_9\",\"type\":\"tool_search_call\",\"status\":\"completed\",\"call_id\":\"search_9\",\"execution\":\"client\",\"arguments\":{\"query\":\"read files\",\"limit\":1}}}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"output\":[{\"id\":\"ts_9\",\"type\":\"tool_search_call\",\"status\":\"completed\",\"call_id\":\"search_9\",\"execution\":\"client\",\"arguments\":{\"query\":\"read files\",\"limit\":1}}]}}\n\n";
    const SECOND_SSE: &str = "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_2\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"done\"}]}]}}\n\n";

    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let base_url = super::spawn_recording_server(
        vec![
            ("/responses", 200, FIRST_SSE),
            ("/responses", 200, SECOND_SSE),
        ],
        Arc::clone(&bodies),
    )
    .await;

    let body = json!({
        "model": "gpt-5.5",
        "input": [
            { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "go" }] }
        ]
    });
    let response = send_responses_request(&base_url, "secret", &[], None, &body, None)
        .await
        .unwrap();

    let tools = vec![
        roder_api::tools::ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file from the workspace".to_string(),
            parameters: json!({ "type": "object" }),
        },
        roder_api::tools::ToolSpec {
            name: "deploy_app".to_string(),
            description: "Deploy the application".to_string(),
            parameters: json!({ "type": "object" }),
        },
    ];
    let catalog = ToolSearchCatalog::build(&tools, &ToolSearchConfig::default());
    let mut stream = stream_responses_sse_with_client_tool_search(
        response.response,
        ToolNameMapper::new(),
        response.retry_events,
        response.idle_timeout,
        Some(ClientToolSearchContext {
            base_url: base_url.clone(),
            api_key: "secret".to_string(),
            headers: Vec::new(),
            extra_header: None,
            body: body.clone(),
            policy: None,
            definitions: tools
                .iter()
                .map(|tool| {
                    (
                        tool.name.clone(),
                        json!({ "type": "function", "name": tool.name, "description": tool.description, "parameters": tool.parameters }),
                    )
                })
                .collect(),
            catalog,
        }),
    );

    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event.expect("stream event"));
    }

    let completions: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::Completed(metadata) => Some(metadata),
            _ => None,
        })
        .collect();
    assert_eq!(completions.len(), 1, "{events:?}");
    assert_eq!(
        completions[0].provider_response_id.as_deref(),
        Some("resp_2")
    );

    let search_completed = events
        .iter()
        .find_map(|event| match event {
            InferenceEvent::HostedToolCallCompleted(call) if call.name == "tool_search" => {
                Some(call)
            }
            _ => None,
        })
        .expect("client search completion");
    let arguments: Value = serde_json::from_str(&search_completed.arguments).unwrap();
    assert_eq!(arguments["executor"], "client");
    assert_eq!(arguments["selected_tools"][0], "read_file");

    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    let second: Value = serde_json::from_str(&bodies[1]).unwrap();
    let input = second["input"].as_array().unwrap();
    let echoed = input
        .iter()
        .find(|item| item["type"] == "tool_search_call")
        .expect("echoed tool_search_call");
    assert_eq!(echoed["id"], "ts_9");
    let output = input
        .iter()
        .find(|item| item["type"] == "tool_search_output")
        .expect("tool_search_output item");
    assert_eq!(output["call_id"], "search_9");
    assert_eq!(output["status"], "completed");
    assert_eq!(output["execution"], "client");
    assert_eq!(output["tools"].as_array().unwrap().len(), 1);
    assert_eq!(output["tools"][0]["name"], "read_file");
    assert_eq!(output["tools"][0]["parameters"], json!({"type": "object"}));
}

#[tokio::test]
async fn invalid_history_fails_without_discarding_tool_results() {
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let base_url = super::spawn_recording_server(
        vec![
            (
                "/responses",
                400,
                r#"{"error":{"message":"No tool call found for function call output with call_id call_missing.","type":"invalid_request_error","param":"input","code":null}}"#,
            ),
            (
                "/responses",
                200,
                "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            ),
        ],
        Arc::clone(&bodies),
    )
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_max_attempts: 2,
        provider_retry_initial_backoff_ms: 0,
        ..ReliabilityRequestPolicy::default()
    };

    let error = send_responses_request(
        &base_url,
        "secret",
        &[],
        None,
        &json!({
            "model": "gpt-5.5",
            "input": [
                { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "continue" }] },
                { "type": "function_call_output", "call_id": "call_missing", "output": "stale" },
                { "type": "function_call_output", "call_id": "call_ok", "output": "keep" }
            ]
        }),
        Some(&policy),
    )
    .await
    .err()
    .unwrap();

    assert_eq!(
        error.downcast_ref::<ProviderFailure>().unwrap().kind,
        ProviderFailureKind::InvalidRequest
    );
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].contains("call_missing"));
    assert!(bodies[0].contains("call_ok"));
}

#[tokio::test]
async fn responses_stream_surfaces_silent_provider_timeout() {
    let base_url = super::spawn_silent_responses_server().await;
    let response = send_responses_request_with_idle_timeout(
        &base_url,
        "secret",
        &[],
        None,
        &json!({ "model": "gpt-5.5" }),
        None,
        Duration::from_millis(50),
    )
    .await
    .unwrap();

    let mut stream = stream_responses_sse_with_client_tool_search(
        response.response,
        ToolNameMapper::new(),
        Vec::new(),
        response.idle_timeout,
        None,
    );
    let next = tokio::time::timeout(Duration::from_secs(1), stream.next())
        .await
        .expect("silent responses stream should surface an idle timeout");

    let error = next
        .expect("stream should yield the timeout error")
        .expect_err("silent responses stream should yield an error");

    assert_eq!(
        error.to_string(),
        "Responses stream read failed: kind=timeout; idle_timeout_ms=50; provider_request_id=req_timeout_test; cause=error decoding response body: request or response body error: operation timed out"
    );
}

#[tokio::test]
async fn responses_request_surfaces_silent_headers_timeout() {
    let base_url = super::spawn_silent_headers_server().await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_max_attempts: 1,
        ..ReliabilityRequestPolicy::default()
    };
    let result = send_responses_request_with_idle_timeout(
        &base_url,
        "secret",
        &[],
        None,
        &json!({ "model": "gpt-5.5" }),
        Some(&policy),
        Duration::from_millis(50),
    )
    .await;
    let error = match result {
        Ok(_) => panic!("silent response headers should time out"),
        Err(error) => error,
    };

    assert!(
        error.to_string().contains("timed out") || error.to_string().contains("timeout"),
        "expected timeout error, got {error:#}"
    );
}

#[tokio::test]
async fn stream_turn_without_key_fails_naming_the_env_var() {
    let engine = OpenAiResponsesEngine::new(None);
    assert_eq!(engine.metadata().auth_configured, Some(false));

    let err = match engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            super::request(),
        )
        .await
    {
        Ok(_) => panic!("missing key must fail at call time"),
        Err(err) => err,
    };

    assert_eq!(
        err.to_string(),
        "OpenAI API key is missing; set OPENAI_API_KEY or configure it from the provider menu"
    );
}

#[tokio::test]
async fn xai_stream_turn_without_key_fails_naming_the_env_var() {
    let engine = OpenAiResponsesEngine::new_with_config(
        None,
        PROVIDER_XAI,
        "http://127.0.0.1:9",
        Vec::new(),
    );

    let err = match engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            super::request(),
        )
        .await
    {
        Ok(_) => panic!("missing key must fail at call time"),
        Err(err) => err,
    };

    assert_eq!(
        err.to_string(),
        "xAI API key is missing; set XAI_API_KEY or configure it from the provider menu"
    );
}

#[tokio::test]
async fn openrouter_stream_turn_sends_model_provider_routing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let body = loop {
            let mut buf = [0_u8; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buf[..n]);
            let Some(end) = bytes.windows(4).position(|chunk| chunk == b"\r\n\r\n") else {
                continue;
            };
            let headers = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            if bytes.len() >= end + 4 + length {
                break serde_json::from_slice::<Value>(&bytes[end + 4..end + 4 + length]).unwrap();
            }
        };
        let _ = socket
            .write_all(
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
        body
    });
    let routing = json!({ "only": ["deepinfra/fp8"], "allow_fallbacks": false });
    let engine = OpenAiResponsesEngine::new_openrouter_provider(
        Some("secret".to_string()),
        format!("http://{addr}"),
        Vec::new(),
    )
    .with_openrouter_routing(OpenRouterRouting::from_config(
        None,
        HashMap::from([(
            "deepseek/deepseek-v4.1-flash".to_string(),
            routing.as_object().unwrap().clone(),
        )]),
        Some("flex".to_string()),
    ));
    let mut request = super::request();
    request.model = ModelSelection::roder(PROVIDER_OPENROUTER, "deepseek/deepseek-v4.1-flash");

    if let Ok(mut stream) = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            request,
        )
        .await
    {
        while stream.next().await.is_some() {}
    }

    let body = server.await.unwrap();
    assert_eq!(body["model"], "deepseek/deepseek-v4.1-flash");
    assert_eq!(body["provider"], routing);
    assert_eq!(body["service_tier"], "flex");
}

#[test]
fn openrouter_dialect_sets_clamped_x_session_id_header() {
    use crate::dialect::{OpenRouterDialect, ResponsesDialect};
    assert_eq!(
        OpenRouterDialect.conversation_id_header("thread-123"),
        Some(("x-session-id", "thread-123"))
    );
    let long = "a".repeat(300);
    let (_, value) = OpenRouterDialect.conversation_id_header(&long).unwrap();
    assert_eq!(value.len(), 256);
    assert!(OpenRouterDialect.conversation_id_header("").is_none());
}

#[tokio::test]
async fn codex_http_zstd_turn_state_and_separated_timeouts() {
    use crate::response_stream::stream_responses_sse_with_options;
    use crate::response_transport::{
        codex_turn_state_key, encode_responses_request_body,
        send_responses_request_with_codex_state, send_responses_request_with_timeouts,
    };
    use futures::StreamExt;
    use roder_api::tool_schema::ToolNameMapper;

    let raw = bytes::Bytes::from_static(br#"{"model":"gpt-6-luna","input":[{"role":"user"}]}"#);
    let (compressed, encoding) = encode_responses_request_body(true, raw.clone()).unwrap();
    assert_eq!(encoding, Some("zstd"));
    assert_eq!(zstd::bulk::decompress(&compressed, 1024).unwrap(), raw);

    let (plain, plain_encoding) = encode_responses_request_body(false, raw.clone()).unwrap();
    assert_eq!(plain_encoding, None);
    assert_eq!(plain, raw);

    // Codex HTTP integration: Content-Encoding: zstd wire body + sticky x-codex-turn-state
    // capture, replay, account isolation, and eviction on non-2xx failure.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured_reqs = Arc::new(std::sync::Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let recorded = Arc::clone(&captured_reqs);
    let server = tokio::spawn(async move {
        for turn in 0..4 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let (header_end, content_len, headers) = loop {
                let mut buf = [0_u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
                if let Some(end) = bytes.windows(4).position(|chunk| chunk == b"\r\n\r\n") {
                    let hdr = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                    let len = hdr
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    break (end + 4, len, hdr);
                }
            };
            while bytes.len() < header_end + content_len {
                let mut buf = [0_u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
            }
            let body = bytes[header_end..header_end + content_len].to_vec();
            recorded.lock().unwrap().push((headers, body));
            let sse =
                "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_sticky\"}}\n\n";
            let reply = if turn == 2 {
                let err_body = "{\"error\":{\"message\":\"stale turn state\"}}";
                format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    err_body.len(),
                    err_body
                )
            } else {
                let extra = if turn == 0 {
                    "x-codex-turn-state: sticky-route-xyz\r\n"
                } else {
                    ""
                };
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",
                    sse.len(),
                    extra,
                    sse
                )
            };
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    let base_url = format!("http://{addr}");
    let headers_acct1 = vec![
        ("session_id".into(), "thread-sticky-1".into()),
        ("ChatGPT-Account-Id".into(), "acct-1".into()),
    ];
    let headers_acct2 = vec![
        ("session_id".into(), "thread-sticky-1".into()),
        ("ChatGPT-Account-Id".into(), "acct-2".into()),
    ];
    let key_acct1 = codex_turn_state_key(&base_url, &headers_acct1, "secret", "thread-sticky-1");
    let key_acct2 = codex_turn_state_key(&base_url, &headers_acct2, "secret", "thread-sticky-1");
    assert_ne!(key_acct1, key_acct2);

    // Turn 0 (200 + x-codex-turn-state), Turn 1 (replays sticky state), Turn 2 (400 clears sticky state)
    for turn in 0..3 {
        let res = send_responses_request_with_codex_state(
            &base_url,
            "secret",
            &headers_acct1,
            None,
            &json!({ "model": "gpt-6-luna" }),
            None,
            true,
            Some(&key_acct1),
        )
        .await;
        if turn < 2 {
            res.unwrap();
        } else {
            assert!(res.is_err());
        }
    }
    // Turn 3 must NOT replay the cleared sticky token
    send_responses_request_with_codex_state(
        &base_url,
        "secret",
        &headers_acct1,
        None,
        &json!({ "model": "gpt-6-luna" }),
        None,
        true,
        Some(&key_acct1),
    )
    .await
    .unwrap();
    server.await.unwrap();
    {
        let captured = captured_reqs.lock().unwrap();
        assert!(captured[0].0.contains("content-encoding: zstd"));
        let decoded0 = zstd::bulk::decompress(&captured[0].1, 4096).unwrap();
        let json0: Value = serde_json::from_slice(&decoded0).unwrap();
        assert_eq!(json0["model"], "gpt-6-luna");
        assert!(!captured[0].0.contains("x-codex-turn-state:"));
        assert!(captured[1].0.contains("session_id: thread-sticky-1"));
        assert!(
            captured[1]
                .0
                .contains("x-codex-turn-state: sticky-route-xyz")
        );
        assert!(
            captured[2]
                .0
                .contains("x-codex-turn-state: sticky-route-xyz")
        );
        assert!(
            !captured[3].0.contains("x-codex-turn-state:"),
            "stale turn state should be evicted after non-2xx failure: {}",
            captured[3].0
        );
    }

    // Separated header_timeout vs idle_timeout:
    // 1) header_timeout (1s) lets headers arrive at 120ms, then stream_responses_sse enforces 40ms idle timeout.
    let slow_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow_addr = slow_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = slow_listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_millis(120)).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.flush().await;
        // Stall body chunks longer than idle_timeout (40ms)
        tokio::time::sleep(Duration::from_millis(250)).await;
    });
    let slow_resp = send_responses_request_with_timeouts(
        &format!("http://{slow_addr}"),
        "secret",
        &[],
        None,
        &json!({ "model": "gpt-5.5" }),
        None,
        Duration::from_secs(1),
        Duration::from_millis(40),
        false,
        None,
    )
    .await
    .unwrap();
    assert!(slow_resp.response.status().is_success());
    let mut sse_stream = stream_responses_sse_with_options(
        slow_resp.response,
        ToolNameMapper::new(),
        slow_resp.retry_events,
        slow_resp.idle_timeout,
        slow_resp.enforce_stream_idle_timeout,
        None,
    );
    let stream_err = loop {
        match sse_stream.next().await {
            Some(Ok(_)) => continue,
            Some(Err(err)) => break err,
            None => panic!("expected SSE stream idle timeout error"),
        }
    };
    assert!(
        stream_err
            .to_string()
            .contains("Responses stream read failed: kind=timeout; idle_timeout_ms=40"),
        "expected SSE idle timeout error, got {stream_err:#}"
    );

    // 2) Conversely, a tighter header_timeout (40ms) fails fast even when idle_timeout is 2s.
    let silent_base = super::spawn_silent_headers_server().await;
    let fast_hdr_err = send_responses_request_with_timeouts(
        &silent_base,
        "secret",
        &[],
        None,
        &json!({ "model": "gpt-5.5" }),
        Some(&ReliabilityRequestPolicy {
            provider_retry_max_attempts: 1,
            ..ReliabilityRequestPolicy::default()
        }),
        Duration::from_millis(40),
        Duration::from_secs(2),
        false,
        None,
    )
    .await
    .err()
    .unwrap();
    assert!(
        fast_hdr_err
            .to_string()
            .contains("waiting for response headers after 40ms"),
        "expected header timeout error, got {fast_hdr_err:#}"
    );
}
