//! Shared test fixtures and test module registry for `roder-ext-openai-responses`.

mod audit_regressions;
mod capabilities_and_tier_tests;
mod computer_notes_tests;
mod computer_tests;
mod image_replay_tests;
mod instruction_placement_tests;
mod mapping_tests;
mod model_cache_tests;
mod native_compaction_transaction_tests;
mod patch_stream_tests;
mod replay_tests;
mod stream_events_tests;
mod stream_fuzz_tests;
mod streamed_response_history_tests;
mod tool_search_stream_tests;
mod transport_tests;
mod turn_state_tests;
mod websocket_stream_tests;
mod websocket_tests;

use std::sync::Arc;
use std::time::Duration;

use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchConfig, InstructionBundle, ModelSelection, OutputConfig,
    ReasoningConfig, RuntimeHints,
};
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::dialect::OpenAiDialect;
use crate::replay::response_input_items;
use crate::tool_definitions::responses_tools;

/// A WebSocket target with no extra headers, inside turn `turn-1`.
pub(crate) fn ws_target<'a>(
    base_url: &'a str,
    token: &'a str,
    thread_id: &'a str,
) -> crate::response_websocket::WebsocketTarget<'a> {
    crate::response_websocket::WebsocketTarget {
        base_url,
        token,
        headers: &[],
        thread_id,
        turn_id: "turn-1",
    }
}

pub(crate) fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("openai", "gpt-5.5"),
        instructions: InstructionBundle {
            system: Some("be helpful".to_string()),
            developer: None,
            developer_context: None,
        },
        transcript: vec![
            TranscriptItem::UserMessage(UserMessage::text("Hello")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "Hi".to_string(),
                phase: None,
            }),
        ],
        tools: vec![roder_api::tools::ToolSpec {
            name: "echo".to_string(),
            description: "echo text".to_string(),
            parameters: json!({ "type": "object" }),
        }],
        tool_choice: roder_api::tools::ToolChoice::Auto,
        reasoning: ReasoningConfig {
            enabled: true,
            level: Some("medium".to_string()),
        },
        output: OutputConfig {
            max_tokens: Some(200),
            temperature: Some(0.2),
            top_p: None,
            response_format: Some(json!({ "type": "json_object" })),
        },
        runtime: RuntimeHints {
            trace_id: None,
            prompt_cache_key: Some("cache-key".to_string()),
            auto_compact_token_limit: Some(200_000),
            parallel_tool_calls: Some(true),
            hosted_web_search: HostedWebSearchConfig::disabled(),
            ..RuntimeHints::default()
        },
        metadata: json!({}),
    }
}

pub(crate) fn input_items(request: &AgentInferenceRequest) -> Vec<Value> {
    let (_, tool_name_map) = responses_tools(request, &OpenAiDialect);
    response_input_items(request, &tool_name_map, &OpenAiDialect, true)
}

pub(crate) async fn spawn_models_server(routes: Vec<(&'static str, u16, &'static str)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (expected_path, status, body) in routes {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0_u8; 2048];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]);
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            assert_eq!(path, expected_path);
            let status_text = if status == 200 { "OK" } else { "Not Found" };
            let response = format!(
                "HTTP/1.1 {status} {status_text}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    format!("http://{addr}")
}

pub(crate) async fn spawn_recording_server(
    routes: Vec<(&'static str, u16, &'static str)>,
    bodies: Arc<std::sync::Mutex<Vec<String>>>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (expected_path, status, body) in routes {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0_u8; 4096];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]);
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            assert_eq!(path, expected_path);
            let req_body = request
                .split_once("\r\n\r\n")
                .map(|(_, body)| body)
                .unwrap_or("");
            bodies.lock().unwrap().push(req_body.to_string());
            let status_text = if status == 200 { "OK" } else { "Bad Request" };
            let response = format!(
                "HTTP/1.1 {status} {status_text}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    format!("http://{addr}")
}

pub(crate) async fn spawn_silent_responses_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0_u8; 2048];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        assert_eq!(path, "/responses");
        let response = concat!(
            "HTTP/1.1 200 OK\r\n",
            "content-type: text/event-stream\r\n",
            "x-request-id: req_timeout_test\r\n",
            "connection: keep-alive\r\n",
            "\r\n"
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
    });
    format!("http://{addr}")
}

pub(crate) async fn spawn_silent_headers_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0_u8; 2048];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        assert_eq!(path, "/responses");
        tokio::time::sleep(Duration::from_secs(2)).await;
    });
    format!("http://{addr}")
}
