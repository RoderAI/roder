use futures::StreamExt;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceEvent, InstructionBundle, ModelSelection,
    OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::provider_error::{ProviderFailure, ProviderFailureKind, classify_http_failure};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_ext_openai_chat_completions::{
    ChatCompletionsRequestConfig, ChatThinkingMode, OpenAiChatCompletionsEngine,
    stream_chat_completions,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn sample_request(provider: &str, model: &str) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(provider, model),
        instructions: InstructionBundle::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("hello"))],
        tools: Vec::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

#[test]
fn openai_engine_uses_unified_streaming_capabilities_and_body() {
    let engine = OpenAiChatCompletionsEngine::new("test_key".into());
    assert_eq!(engine.id(), "openai-chat-completions");
    let caps = engine.capabilities();
    assert!(caps.streaming && caps.tool_calls && caps.image_input && caps.structured_output);
    let mut req = sample_request("openai-chat-completions", "gpt-4o");
    req.output.max_tokens = Some(50);
    req.output.response_format = Some(json!({ "type": "json_object" }));
    let body = engine.build_request_body(&req);
    assert_eq!(body["stream"], true);
    assert_eq!(body["max_tokens"], 50);
    assert_eq!(body["response_format"], json!({ "type": "json_object" }));
}

#[tokio::test]
async fn stream_chat_completions_wires_headers_thinking_and_omits_optional_flags() {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"reasoning_content\":\"think \",\"content\":\"hi\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":5,\"total_tokens\":6,\"completion_tokens_details\":{\"reasoning_tokens\":3}}}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let mut req = sample_request("deepseek", "deepseek-v4-flash");
    req.reasoning = ReasoningConfig {
        enabled: true,
        level: Some("medium".into()),
    };
    req.tools = vec![ToolSpec {
        name: "run command".into(),
        description: "Run".into(),
        parameters: json!({ "type": "object", "properties": {} }),
    }];
    let mut config =
        ChatCompletionsRequestConfig::bearer("DeepSeek Platform", server.base_url.clone(), "k");
    config.thinking_mode = ChatThinkingMode::DeepSeekToggle;
    config.include_stream_usage = false;
    config.include_parallel_tool_calls = false;

    let mut stream = stream_chat_completions(config, req).await.unwrap();
    let mut events = Vec::new();
    while let Some(ev) = stream.next().await {
        events.push(ev.unwrap());
    }
    assert!(
        events
            .iter()
            .any(|e| matches!(e, InferenceEvent::ReasoningDelta(d) if d.text == "think "))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, InferenceEvent::MessageDelta(d) if d.text == "hi"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, InferenceEvent::Usage(u) if u.reasoning_tokens == 3))
    );
    let (_, body) = server.request.await.unwrap();
    assert_eq!(body["thinking"], json!({ "type": "enabled" }));
    assert_eq!(body["reasoning_effort"], "high");
    assert!(body.get("stream_options").is_none());
    assert!(body.get("parallel_tool_calls").is_none());
    assert_eq!(body["tools"][0]["function"]["name"], "run_command");
}

#[tokio::test]
async fn error_status_scrubs_secrets_and_classifies_context_overflow_and_413() {
    let base_url = spawn_error_server(
        "HTTP/1.1 401 Unauthorized",
        "{\"error\":\"bad api-key tp-secret\"}",
    )
    .await;
    let err = stream_chat_completions(
        ChatCompletionsRequestConfig::api_key_header("Xiaomi MiMo", base_url, "tp-secret"),
        sample_request("xiaomi-mimo", "mimo-v2.5-pro"),
    )
    .await
    .err()
    .expect("expected 401");
    assert_eq!(
        err.downcast_ref::<ProviderFailure>().map(|f| f.kind),
        Some(ProviderFailureKind::Authentication)
    );
    let err = err.to_string();
    assert!(err.contains("401"));
    assert!(!err.contains("tp-secret"));
    assert!(err.contains("<redacted>"));

    let key = "secret-crossing-boundary";
    let overflow_body = format!(
        "{}{key}{}",
        "x".repeat(4_080),
        r#"{"error":{"code":"exceed_context_size_error"}}"#
    );
    let overflow_err =
        classify_http_failure("Custom", "Chat Completions", 400, &overflow_body, &[key]);
    assert_eq!(
        overflow_err.kind,
        ProviderFailureKind::ContextWindowExceeded
    );
    assert!(!overflow_err.to_string().contains(key));

    let big_err = classify_http_failure(
        "Custom",
        "Chat Completions",
        413,
        &format!("{}é", "x".repeat(4_095)),
        &[],
    );
    assert_eq!(big_err.kind, ProviderFailureKind::RequestTooLarge);
}

#[tokio::test]
async fn openrouter_config_sends_session_header_max_completion_tokens_and_roundtrips_reasoning_details()
 {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-or-1\",\"choices\":[{\"delta\":{\"reasoning\":\"step 1 \",\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"step 1 \",\"format\":\"unknown\",\"index\":0}]},\"finish_reason\":null}]}\r\n\r\ndata: {\"id\":\"chat-or-1\",\"choices\":[{\"delta\":{\"reasoning\":\"done\",\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"done\",\"signature\":\"sig-1\",\"index\":0}],\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"bash\",\"arguments\":\"{\\\"cmd\\\":\\\"ls\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let mut req = sample_request("openrouter", "deepseek/deepseek-v4.1-flash-1017");
    req.output.max_tokens = Some(2048);
    req.runtime.trace_id = Some("conv-openrouter-42".into());
    req.tools = vec![ToolSpec {
        name: "bash".into(),
        description: "Run".into(),
        parameters: json!({ "type": "object", "properties": {} }),
    }];

    let cfg = ChatCompletionsRequestConfig::openrouter(server.base_url.clone(), "or-key");
    let mut stream = stream_chat_completions(cfg.clone(), req.clone())
        .await
        .unwrap();
    let mut metadata = None;
    while let Some(ev) = stream.next().await {
        if let InferenceEvent::ProviderMetadata(m) = ev.unwrap()
            && m.get("reasoning_details").is_some()
        {
            metadata = Some(m);
        }
    }
    let metadata = metadata.expect("expected reasoning_details ProviderMetadata");
    let (headers, body) = server.request.await.unwrap();
    assert!(
        headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("x-session-id: conv-openrouter-42")),
        "missing x-session-id header: {headers:?}"
    );
    assert_eq!(body["max_completion_tokens"], 2048);
    assert!(body.get("max_tokens").is_none());

    let server2 = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-or-2\",\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let cfg2 = ChatCompletionsRequestConfig::openrouter(server2.base_url.clone(), "or-key");
    let mut req2 = sample_request("openrouter", "deepseek/deepseek-v4.1-flash-1017");
    req2.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("go")),
        TranscriptItem::ProviderMetadata(metadata),
        TranscriptItem::ToolCall(roder_api::transcript::ToolCallRecord {
            id: "call_1".into(),
            name: "bash".into(),
            arguments: "{\"cmd\":\"ls\"}".into(),
        }),
        TranscriptItem::ToolResult(roder_api::transcript::ToolResultRecord {
            id: "call_1".into(),
            name: Some("bash".into()),
            result: "ok".into(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let mut stream2 = stream_chat_completions(cfg2, req2).await.unwrap();
    while let Some(ev) = stream2.next().await {
        ev.unwrap();
    }
    let (_, body2) = server2.request.await.unwrap();
    let assistant = &body2["messages"][1];
    assert_eq!(assistant["role"], "assistant");
    assert_eq!(assistant["reasoning_details"][0]["text"], "step 1 done");
    assert_eq!(assistant["reasoning_details"][0]["signature"], "sig-1");
    assert!(assistant.get("reasoning_content").is_none());
}

struct CapturedChatServer {
    base_url: String,
    request: tokio::sync::oneshot::Receiver<(Vec<String>, Value)>,
}

async fn spawn_chat_server(
    expected_path: &'static str,
    response_body: &'static str,
) -> CapturedChatServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = vec![0_u8; 16 * 1024];
        let n = stream.read(&mut buf).await.unwrap();
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("");
        assert_eq!(path, expected_path);
        let headers = req
            .lines()
            .skip(1)
            .take_while(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        let body = req.split("\r\n\r\n").nth(1).unwrap_or_default();
        tx.send((headers, serde_json::from_str(body).unwrap()))
            .unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{response_body}",
            response_body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    CapturedChatServer {
        base_url: format!("http://{addr}"),
        request: rx,
    }
}

async fn spawn_error_server(status_line: &'static str, response_body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = vec![0_u8; 16 * 1024];
        let _ = stream.read(&mut buf).await.unwrap();
        let response = format!(
            "{status_line}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{response_body}",
            response_body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    format!("http://{addr}")
}
