use futures::StreamExt;
use roder_api::catalog::{PROVIDER_CODEX, PROVIDER_OPENAI};
use roder_api::inference::{
    HostedWebSearchMode, InferenceEngine, InferenceEvent, InferenceTurnContext,
};
use roder_api::provider_capabilities::{RemoteCompaction, ResponsesProviderCapabilities};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::engine::OpenAiResponsesEngine;

#[test]
fn protocol_support_is_distinct_from_native_requirement() {
    for (protocol, supported) in [
        (None, false),
        (Some(RemoteCompaction::Unsupported), false),
        (Some(RemoteCompaction::V2), true),
    ] {
        let engine = OpenAiResponsesEngine::new_custom_provider(
            None,
            "custom",
            "Custom",
            "https://custom.example/v1",
            ResponsesProviderCapabilities {
                remote_compaction: protocol,
                ..Default::default()
            },
        );
        assert_eq!(engine.supports_native_compaction(), supported);
        assert!(!engine.requires_native_compaction());
    }
    for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
        let engine = OpenAiResponsesEngine::new_with_provider_id(None, provider);
        assert!(engine.supports_native_compaction());
        assert!(engine.requires_native_compaction());
    }
}

#[test]
fn web_ceiling_only_restricts_live_search_and_cannot_enable_disabled_search() {
    for ceiling in [None, Some(false), Some(true)] {
        let engine = OpenAiResponsesEngine::new_custom_provider(
            None,
            "custom",
            "Custom",
            "https://custom.example/v1",
            ResponsesProviderCapabilities {
                external_web_access: ceiling,
                ..Default::default()
            },
        );
        for mode in [
            HostedWebSearchMode::Disabled,
            HostedWebSearchMode::Cached,
            HostedWebSearchMode::Live,
        ] {
            let mut request = super::request();
            request.runtime.hosted_web_search.mode = mode;
            engine.apply_provider_capabilities(&mut request);
            let expected = if mode == HostedWebSearchMode::Live && ceiling == Some(false) {
                HostedWebSearchMode::Cached
            } else {
                mode
            };
            assert_eq!(request.runtime.hosted_web_search.mode, expected);
            let body = OpenAiResponsesEngine::map_request(&request);
            let search = body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["type"] == "web_search");
            if expected == HostedWebSearchMode::Disabled {
                assert!(search.is_none());
            } else {
                assert_eq!(
                    search.unwrap()["external_web_access"],
                    expected == HostedWebSearchMode::Live
                );
            }
        }
    }
}

#[tokio::test]
async fn ordinary_custom_turn_enforces_web_ceiling_on_the_wire() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0; 4096];
        let header_end = loop {
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buf[..n]);
            if let Some(end) = bytes.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end + 4;
            }
        };
        let length: usize = String::from_utf8_lossy(&bytes[..header_end])
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .and_then(|value| value.trim().parse().ok())
            })
            .unwrap();
        while bytes.len() < header_end + length {
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buf[..n]);
        }
        let body: Value = serde_json::from_slice(&bytes[header_end..]).unwrap();
        assert_eq!(body["tools"][0]["type"], "web_search");
        assert_eq!(body["tools"][0]["external_web_access"], false);
        let event = json!({
            "type":"response.completed",
            "response":{"id":"custom-turn","output":[]}
        });
        let sse = format!("data: {event}\n\n");
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    });
    let engine = OpenAiResponsesEngine::new_custom_provider(
        Some("fixture-key".into()),
        "custom",
        "Custom",
        url,
        ResponsesProviderCapabilities {
            external_web_access: Some(false),
            ..Default::default()
        },
    );
    let mut request = super::request();
    request.model.provider = "custom".into();
    request.runtime.hosted_web_search.mode = HostedWebSearchMode::Live;
    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap();
    let mut completed = false;
    while let Some(event) = stream.next().await {
        completed |= matches!(event.unwrap(), InferenceEvent::Completed(_));
    }
    assert!(completed);
    server.await.unwrap();
}

#[test]
fn openai_default_service_tier_yields_to_request_override() {
    let engine = OpenAiResponsesEngine::new(None).with_service_tier(Some("ultrafast".into()));
    let mut body = json!({"model": "gpt-6.1-sol"});
    engine.apply_service_tier(&mut body);
    assert_eq!(body["service_tier"], "ultrafast");

    let mut body = json!({"service_tier": "default"});
    engine.apply_service_tier(&mut body);
    assert_eq!(body["service_tier"], "default");

    for tier in [None, Some("  ".into())] {
        let engine = OpenAiResponsesEngine::new(None).with_service_tier(tier);
        let mut body = json!({});
        engine.apply_service_tier(&mut body);
        assert_eq!(body, json!({}));
    }

    for provider in ["codex", "openrouter", "xai", "fireworks", "custom"] {
        let engine = OpenAiResponsesEngine::new_with_provider_id(None, provider)
            .with_service_tier(Some("ultrafast".into()));
        let mut body = json!({});
        engine.apply_service_tier(&mut body);
        assert_eq!(body, json!({}), "{provider}");
    }
}

#[tokio::test]
async fn configured_tier_reaches_http_request_and_runtime_hint_wins() {
    for (override_tier, persistent) in [
        (None, false),
        (Some("default"), false),
        (Some("priority"), true),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let body = loop {
                let mut chunk = [0; 4096];
                let count = socket.read(&mut chunk).await.unwrap();
                assert_ne!(count, 0);
                bytes.extend_from_slice(&chunk[..count]);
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
                    break serde_json::from_slice::<Value>(&bytes[end + 4..end + 4 + length])
                        .unwrap();
                }
            };
            socket
                .write_all(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            body
        });
        let engine = OpenAiResponsesEngine::new_with_config(
            Some("test-key".into()),
            PROVIDER_OPENAI,
            format!("http://{address}"),
            Vec::new(),
        )
        .with_service_tier(Some("ultrafast".into()));
        let mut request = super::request();
        request.runtime.service_tier = override_tier.map(str::to_string);
        if persistent {
            request.model.model = "gpt-6.3-astra".into();
            request.reasoning.level = Some("persistent".into());
        }
        let _ = engine
            .stream_turn(
                InferenceTurnContext {
                    thread_id: "thread",
                    turn_id: "turn",
                    tool_executor: None,
                },
                request,
            )
            .await;
        let body = server.await.unwrap();
        if persistent {
            assert!(body.get("service_tier").is_none());
            assert_eq!(
                body["reasoning"],
                json!({"experimental":{"persistent":{"deadline":"24h"}}})
            );
            assert!(
                body["tools"]
                    .as_array()
                    .unwrap()
                    .contains(&json!({"type":"clock"}))
            );
        } else {
            assert_eq!(body["service_tier"], override_tier.unwrap_or("ultrafast"));
        }
    }
}

#[test]
fn verbosity_is_sent_beside_any_response_format() {
    let mut request = crate::tests::request();
    request.runtime.verbosity = Some("low".into());
    request.output.response_format = None;
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["text"], json!({"verbosity": "low"}));

    request.output.response_format = Some(json!({"type": "json_object"}));
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(
        body["text"],
        json!({"format": {"type": "json_object"}, "verbosity": "low"})
    );
}
