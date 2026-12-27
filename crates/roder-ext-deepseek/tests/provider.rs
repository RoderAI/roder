use futures::StreamExt;
use roder_api::catalog::PROVIDER_DEEPSEEK;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceProviderContext, InferenceTurnContext,
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{
    InputImage, ReasoningSummary, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};
use roder_ext_deepseek::{DeepSeekConfig, DeepSeekExtension, DeepSeekInferenceEngine};
use serde_json::{Value, json};
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Point `RODER_CONFIG_DIR` at an empty temp dir once per test binary so the
/// user's real `~/.roder/config.toml` (which may contain a deepseek key)
/// cannot leak into tests that assert the unauthenticated state.
static CONFIG_ISOLATION: OnceLock<()> = OnceLock::new();

fn isolate_config_dir() {
    CONFIG_ISOLATION.get_or_init(|| {
        let temp =
            std::env::temp_dir().join(format!("roder-ext-deepseek-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        // SAFETY: set once before any test reads the config; all tests run in
        // the same process and never restore a real config dir.
        unsafe {
            std::env::set_var("RODER_CONFIG_DIR", &temp);
        }
    });
}

#[test]
fn installs_deepseek_engine_with_offline_metadata() {
    isolate_config_dir();
    let mut builder = ExtensionRegistryBuilder::new();
    builder
        .install(DeepSeekExtension::new(DeepSeekConfig::default()))
        .unwrap();
    let registry = builder.build().unwrap();
    let engine = registry
        .inference_engine(PROVIDER_DEEPSEEK)
        .expect("deepseek engine registered");

    let metadata = engine.metadata();
    assert_eq!(metadata.name, "DeepSeek Platform");
    assert_eq!(metadata.auth_label.as_deref(), Some("DEEPSEEK_API_KEY"));
    assert_eq!(metadata.auth_configured, Some(false));
}

#[tokio::test]
async fn list_models_returns_built_in_fallback_without_credentials() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder
        .install(DeepSeekExtension::new(DeepSeekConfig::default()))
        .unwrap();
    let registry = builder.build().unwrap();
    let engine = registry.inference_engine(PROVIDER_DEEPSEEK).unwrap();

    let models = engine
        .list_models(InferenceProviderContext {
            provider_id: PROVIDER_DEEPSEEK,
        })
        .await
        .unwrap();
    assert!(models.iter().any(|model| model.id == "deepseek-flash"));
    assert!(models.iter().any(|model| model.id == "deepseek-v4-pro"));
}

#[tokio::test]
async fn stream_turn_fails_locally_without_api_key() {
    isolate_config_dir();
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig::default());
    let error = match engine
        .stream_turn(turn_context(), text_request("deepseek-flash"))
        .await
    {
        Ok(_) => panic!("expected missing-key error"),
        Err(error) => error.to_string(),
    };
    assert!(
        error.contains("DeepSeek API key is missing"),
        "error: {error}"
    );
    assert!(error.contains("DEEPSEEK_API_KEY"), "error: {error}");
    assert!(error.contains("[providers.deepseek]"), "guidance: {error}");
}

#[tokio::test]
async fn stream_turn_sends_bearer_auth_and_model_id() {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig {
        api_key: Some("ds-secret-key".to_string()),
        base_url: Some(server.base_url.clone()),
    });

    let mut stream = engine
        .stream_turn(turn_context(), text_request("deepseek-flash"))
        .await
        .unwrap();
    while stream.next().await.is_some() {}
    let (headers, body) = server.request.await.unwrap();

    assert!(
        headers
            .iter()
            .any(|header| header.eq_ignore_ascii_case("authorization: Bearer ds-secret-key")),
        "headers: {headers:?}"
    );
    assert_eq!(body["model"], "deepseek-flash");
    assert_eq!(body["stream"], true);
}

#[tokio::test]
async fn stream_turn_enables_thinking_mode_with_effort() {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"reasoning_content\":\"cot\",\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig {
        api_key: Some("ds-secret-key".to_string()),
        base_url: Some(server.base_url.clone()),
    });

    let mut request = text_request("deepseek-v4-pro");
    request.reasoning = ReasoningConfig {
        enabled: true,
        level: Some("high".to_string()),
    };
    let mut stream = engine.stream_turn(turn_context(), request).await.unwrap();
    while stream.next().await.is_some() {}
    let (_, body) = server.request.await.unwrap();

    assert_eq!(body["model"], "deepseek-v4-pro");
    assert_eq!(body["thinking"], json!({ "type": "enabled" }));
    assert_eq!(body["reasoning_effort"], "high");
}

#[tokio::test]
async fn stream_turn_disables_thinking_when_reasoning_off() {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig {
        api_key: Some("ds-secret-key".to_string()),
        base_url: Some(server.base_url.clone()),
    });

    let mut stream = engine
        .stream_turn(turn_context(), text_request("deepseek-flash"))
        .await
        .unwrap();
    while stream.next().await.is_some() {}
    let (_, body) = server.request.await.unwrap();

    assert_eq!(body["thinking"], json!({ "type": "disabled" }));
    assert!(body.get("reasoning_effort").is_none());
}

async fn request_body(request: AgentInferenceRequest) -> Value {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig {
        api_key: Some("ds-secret-key".to_string()),
        base_url: Some(server.base_url.clone()),
    });
    let mut stream = engine.stream_turn(turn_context(), request).await.unwrap();
    while stream.next().await.is_some() {}
    server.request.await.unwrap().1
}

#[tokio::test]
async fn tool_calls_always_carry_reasoning_while_thinking() {
    let call = |id: &str| {
        TranscriptItem::ToolCall(ToolCallRecord {
            id: id.to_string(),
            name: "get".to_string(),
            arguments: "{}".to_string(),
        })
    };
    let result = |id: &str| {
        TranscriptItem::ToolResult(ToolResultRecord {
            id: id.to_string(),
            name: Some("get".to_string()),
            result: "7".to_string(),
            display_payload: None,
            is_error: false,
        })
    };
    let mut request = text_request("deepseek-v4-pro");
    request.transcript.extend([
        TranscriptItem::ReasoningSummary(ReasoningSummary {
            text: "plan".to_string(),
        }),
        call("a"),
        result("a"),
        call("b"),
        result("b"),
    ]);
    let body = request_body(request.clone()).await;
    assert!(body["messages"][3].get("reasoning_content").is_none());

    request.reasoning = ReasoningConfig {
        enabled: true,
        level: Some("high".to_string()),
    };
    let body = request_body(request).await;
    assert_eq!(body["messages"][1]["reasoning_content"], "plan");
    assert_eq!(body["messages"][3]["reasoning_content"], "");
}

#[tokio::test]
async fn images_reach_flash_and_are_named_as_missing_to_pro() {
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig::default());
    assert!(engine.capabilities().image_input);
    assert!(engine.tool_result_image_input("deepseek-flash"));
    assert!(!engine.tool_result_image_input("deepseek-v4-pro"));

    let url = "data:image/png;base64,YWJj";
    let with_image = |model| {
        let mut request = text_request(model);
        request.transcript = vec![TranscriptItem::UserMessage(UserMessage::with_images(
            "What is this?",
            vec![InputImage {
                image_url: url.to_string(),
            }],
        ))];
        request
    };
    let body = request_body(with_image("deepseek-flash")).await;
    assert_eq!(body["messages"][0]["content"][1]["image_url"]["url"], url);

    let body = request_body(with_image("deepseek-v4-pro")).await;
    let content = &body["messages"][0]["content"];
    assert_eq!(content[0]["text"], "What is this?");
    assert_eq!(content[1]["type"], "text");
    assert!(content[1]["text"].as_str().unwrap().contains("omitted"));
}

#[tokio::test]
async fn stream_turn_error_body_includes_response_but_scrubs_key() {
    let base_url = spawn_error_server(
        "HTTP/1.1 401 Unauthorized",
        "{\"error\":\"bad key ds-secret-key should not appear\"}",
    )
    .await;
    let engine = DeepSeekInferenceEngine::new(DeepSeekConfig {
        api_key: Some("ds-secret-key".to_string()),
        base_url: Some(base_url),
    });

    let error = match engine
        .stream_turn(turn_context(), text_request("deepseek-flash"))
        .await
    {
        Ok(_) => panic!("expected provider error"),
        Err(error) => error.to_string(),
    };

    assert!(error.contains("401"), "error: {error}");
    assert!(error.contains("authentication or permission failed"));
    assert!(!error.contains("ds-secret-key"), "leaked key: {error}");
    assert!(
        error.contains("bad key") || error.contains("<redacted>"),
        "body should be included: {error}"
    );
}

fn turn_context<'a>() -> InferenceTurnContext<'a> {
    InferenceTurnContext {
        thread_id: "deepseek-test",
        turn_id: "turn-deepseek-test",
        tool_executor: None,
    }
}

fn text_request(model: &str) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(PROVIDER_DEEPSEEK.to_string(), model.to_string()),
        instructions: InstructionBundle::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("hello"))],
        tools: Vec::<ToolSpec>::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig {
            max_tokens: Some(32),
            ..OutputConfig::default()
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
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
        let request = String::from_utf8_lossy(&buf[..n]);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        assert_eq!(path, expected_path);
        let headers = request
            .lines()
            .skip(1)
            .take_while(|line| !line.is_empty())
            .map(|line| line.to_string())
            .collect::<Vec<_>>();
        let body = request.split("\r\n\r\n").nth(1).unwrap_or_default();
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
