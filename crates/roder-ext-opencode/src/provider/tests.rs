use std::fs;
use std::time::Duration;

use futures::StreamExt;
use roder_api::catalog::PROVIDER_OPENCODE;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceEvent, InferenceProviderContext,
    InferenceTurnContext, InstructionBundle, ModelDescriptor, ModelSelection, OutputConfig,
    ReasoningConfig, RuntimeHints,
};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::chat::{
    MISSING_TOOL_RESULT_PLACEHOLDER, chat_messages, chat_tool_choice, chat_tools,
    format_chat_completion_error, send_chat_completion_request,
};
use super::models::{now_unix_secs, save_cached_models};
use super::{OpenCodeConfig, OpenCodeInferenceEngine, OpenCodeProviderSpec};
use roder_api::tool_schema::ToolNameMapper;

fn base_request(model: &str, prompt: &str) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(PROVIDER_OPENCODE.to_string(), model.to_string()),
        instructions: InstructionBundle::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text(prompt))],
        tools: Vec::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

#[test]
fn opencode_metadata_uses_single_provider_id() {
    let engine =
        OpenCodeInferenceEngine::new(OpenCodeConfig::default(), OpenCodeProviderSpec::zen());
    assert_eq!(engine.id(), "opencode");
    assert_eq!(engine.metadata().name, "OpenCode Zen");
    let go = OpenCodeInferenceEngine::new(OpenCodeConfig::default(), OpenCodeProviderSpec::go());
    assert_eq!(go.id(), "opencode-go");
    assert_eq!(go.metadata().name, "OpenCode Go");
}

#[tokio::test]
async fn list_models_returns_cached_models_without_waiting_for_refresh() {
    let cache_file = std::env::temp_dir().join(format!(
        "roder-opencode-models-cache-{}-{}.json",
        std::process::id(),
        now_unix_secs()
    ));
    let model_id = "cached-opencode-model";
    let base_url = "http://127.0.0.1:9";
    let cached_model = ModelDescriptor {
        id: model_id.to_string(),
        name: "Cached OpenCode Model".to_string(),
        context_window: None,
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    };

    unsafe {
        std::env::set_var("RODER_MODELS_CACHE_PATH", &cache_file);
        std::env::set_var("RODER_OPENCODE_MODELS_CACHE_TTL_SECONDS", "0");
    }
    save_cached_models(
        PROVIDER_OPENCODE,
        base_url,
        std::slice::from_ref(&cached_model),
    )
    .unwrap();
    let engine = OpenCodeInferenceEngine::new(
        OpenCodeConfig {
            base_url: Some(base_url.to_string()),
            ..OpenCodeConfig::default()
        },
        OpenCodeProviderSpec::zen(),
    );

    let models = tokio::time::timeout(
        Duration::from_millis(100),
        engine.list_models(InferenceProviderContext {
            provider_id: PROVIDER_OPENCODE,
        }),
    )
    .await
    .expect("cached model listing should not wait for background refresh")
    .unwrap();

    assert_eq!(models, vec![cached_model]);
    unsafe {
        std::env::remove_var("RODER_MODELS_CACHE_PATH");
        std::env::remove_var("RODER_OPENCODE_MODELS_CACHE_TTL_SECONDS");
    }
    let _ = fs::remove_file(cache_file);
}

#[tokio::test]
async fn stream_turn_uses_chat_completions_for_opencode_models() {
    let server = spawn_chat_server(
        "/chat/completions",
        concat!(
            "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"content\":\"Hel\"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\\\"cmd\\\":\"}}]},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chat-1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"date\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\r\n\r\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":4,\"total_tokens\":7}}\r\n\r\n",
            "data: [DONE]\r\n\r\n",
        ),
    )
    .await;
    let engine = OpenCodeInferenceEngine::new(
        OpenCodeConfig {
            api_key: Some("secret".to_string()),
            base_url: Some(server.base_url.clone()),
            project_id: None,
        },
        OpenCodeProviderSpec::zen(),
    );
    let mut request = base_request("mimo-v2.5-free", "hi");
    request.tools = vec![ToolSpec {
        name: "exec_command".to_string(),
        description: "Run a command".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "cmd": { "type": "string" } },
            "required": ["cmd"]
        }),
    }];
    request.runtime.parallel_tool_calls = Some(false);

    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread-1",
                turn_id: "turn-1",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap();
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event.unwrap());
    }
    let request_body = server.request_body.await.unwrap();

    assert_eq!(request_body["model"], "mimo-v2.5-free");
    assert_eq!(request_body["stream"], true);
    assert_eq!(request_body["stream_options"]["include_usage"], true);
    assert_eq!(request_body["parallel_tool_calls"], false);
    assert!(request_body.get("tools").is_some());
    assert!(matches!(
        events.first(),
        Some(InferenceEvent::MessageDelta(delta)) if delta.text == "Hel"
    ));
    assert!(matches!(
        events.iter().find(|event| matches!(event, InferenceEvent::ToolCallCompleted(_))),
        Some(InferenceEvent::ToolCallCompleted(call))
            if call.name == "exec_command" && call.arguments == "{\"cmd\":\"date\"}"
    ));
}

#[tokio::test]
async fn retry_recovers_chat_completion_after_retryable_status() {
    let base_url = spawn_retry_chat_server(vec![
        (503, r#"{"error":"busy"}"#),
        (
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n",
        ),
    ])
    .await;
    let policy = ReliabilityRequestPolicy {
        provider_retry_max_attempts: 2,
        provider_retry_initial_backoff_ms: 0,
        provider_retry_status_codes: vec![503],
        ..ReliabilityRequestPolicy::default()
    };
    let client = roder_http_kit::shared_http_client();
    let request = client
        .post(format!("{base_url}/chat/completions"))
        .bearer_auth("secret")
        .json(&json!({ "model": "opencode/gpt-5.5", "messages": [] }));

    let response = send_chat_completion_request("OpenCode Zen", request, Some(&policy))
        .await
        .unwrap();

    assert!(response.response.status().is_success());
    assert_eq!(
        response.retry_events[0]["kind"],
        "reliability_retry_attempt"
    );
}

#[tokio::test]
async fn profile_request_snapshot_maps_opencode_edit_tool_and_parallel_flag() {
    let server = spawn_chat_server(
        "/chat/completions",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":0,\"total_tokens\":1}}\r\n\r\ndata: [DONE]\r\n\r\n",
    )
    .await;
    let engine = OpenCodeInferenceEngine::new(
        OpenCodeConfig {
            api_key: Some("secret".to_string()),
            base_url: Some(server.base_url.clone()),
            project_id: None,
        },
        OpenCodeProviderSpec::zen(),
    );
    let mut request = base_request("mimo-v2.5-free", "edit");
    request.instructions.developer = Some("profile overlay".to_string());
    request.tools = vec![ToolSpec {
        name: "edit".to_string(),
        description: "Edit a file".to_string(),
        parameters: json!({
            "type": "object",
            "required": ["path", "old_string", "new_string"],
            "properties": {
                "path": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" }
            },
            "additionalProperties": false
        }),
    }];
    request.tool_choice = ToolChoice::Specific("edit".to_string());
    request.runtime.parallel_tool_calls = Some(false);
    request.metadata = json!({
        "modelProfile": {
            "editTool": "edit",
            "schemaPolicy": "standard_required_first",
            "parallelToolCalls": false
        }
    });

    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread-profile",
                turn_id: "turn-profile",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap();
    while stream.next().await.is_some() {}
    let request_body = server.request_body.await.unwrap();

    assert_eq!(request_body["tools"][0]["function"]["name"], "edit");
    assert_eq!(request_body["tool_choice"]["function"]["name"], "edit");
    assert_eq!(request_body["parallel_tool_calls"], false);
    assert_eq!(
        request_body["tools"][0]["function"]["parameters"]["required"],
        json!(["path", "old_string", "new_string"])
    );
}

#[test]
fn normalizes_tool_schema_order_for_opencode_tools() {
    let mut request = base_request("mimo-v2.5-free", "hi");
    request.tools = vec![ToolSpec {
        name: "exec_command".to_string(),
        description: "Run a command".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "command": { "type": "string" } },
            "additionalProperties": false,
            "required": ["command"]
        }),
    }];

    let (tools, tool_name_map) = chat_tools(&request);
    let schema = serde_json::to_string(&tools[0]["function"]["parameters"]).unwrap();

    assert_eq!(tool_name_map.api_name("exec_command"), "exec_command");
    assert!(
        schema.starts_with(r#"{"type":"object","required":["command"],"properties":"#),
        "{schema}"
    );

    request.tool_choice = ToolChoice::Specific("exec_command".to_string());
    assert_eq!(
        chat_tool_choice(&request.tool_choice, &tool_name_map)["function"]["name"],
        "exec_command"
    );
}

#[test]
fn deepseek_style_parallel_tool_calls_coalesce_for_longer_rollouts() {
    let mut request = base_request("deepseek-v4-flash", "");
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text(
            "inspect install scripts and summarize findings",
        )),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "Reading the install and publish scripts.".to_string(),
            phase: None,
        }),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_read_1".to_string(),
            name: "read_file".to_string(),
            arguments: "{\"path\":\"scripts/install-roder.sh\"}".to_string(),
        }),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_read_2".to_string(),
            name: "read_file".to_string(),
            arguments: "{\"path\":\"scripts/publish-latest-roder.sh\"}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_read_1".to_string(),
            name: Some("read_file".to_string()),
            result: "install script contents".to_string(),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_read_2".to_string(),
            name: Some("read_file".to_string()),
            result: "publish script contents".to_string(),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("continue with verification")),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_verify".to_string(),
            name: "read_file".to_string(),
            arguments: "{\"path\":\"scripts/verify-latest-roder.sh\"}".to_string(),
        }),
        // Missing result should still produce a placeholder tool message.
    ];

    let messages = chat_messages(&request, &ToolNameMapper::default());
    let roles: Vec<&str> = messages
        .iter()
        .map(|message| message["role"].as_str().unwrap())
        .collect();
    assert_eq!(
        roles,
        vec![
            "user",
            "assistant",
            "assistant",
            "tool",
            "tool",
            "user",
            "assistant",
            "tool",
        ]
    );

    let parallel = &messages[2];
    assert_eq!(parallel["tool_calls"].as_array().unwrap().len(), 2);
    assert_eq!(parallel["tool_calls"][0]["id"], "call_read_1");
    assert_eq!(parallel["tool_calls"][1]["id"], "call_read_2");
    assert!(parallel["content"].is_null());
    assert_eq!(messages[3]["tool_call_id"], "call_read_1");
    assert_eq!(messages[4]["tool_call_id"], "call_read_2");
    assert_eq!(messages[6]["tool_calls"][0]["id"], "call_verify");
    assert_eq!(messages[7]["content"], MISSING_TOOL_RESULT_PLACEHOLDER);
}

#[test]
fn formats_opencode_model_disabled_and_billing_errors() {
    let disabled = format_chat_completion_error(
        "OpenCode Zen",
        reqwest::StatusCode::UNAUTHORIZED,
        r#"{"type":"error","error":{"type":"ModelError","message":"Model is disabled"}}"#,
    );
    assert!(
        disabled.contains("ModelError: Model is disabled"),
        "{disabled}"
    );

    let billing = format_chat_completion_error(
        "OpenCode Zen",
        reqwest::StatusCode::UNAUTHORIZED,
        r#"{"type":"error","error":{"type":"CreditsError","message":"No payment method. Add a payment method here: https://opencode.ai/billing"}}"#,
    );
    assert!(
        billing.contains("CreditsError: No payment method"),
        "{billing}"
    );
}

struct CapturedChatServer {
    base_url: String,
    request_body: tokio::sync::oneshot::Receiver<Value>,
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
        let body = request.split("\r\n\r\n").nth(1).unwrap_or_default();
        tx.send(serde_json::from_str(body).unwrap()).unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{response_body}",
            response_body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    CapturedChatServer {
        base_url: format!("http://{addr}"),
        request_body: rx,
    }
}

async fn spawn_retry_chat_server(responses: Vec<(u16, &'static str)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = vec![0_u8; 16 * 1024];
            let _ = stream.read(&mut buf).await.unwrap();
            let reason = if status == 200 { "OK" } else { "Retry" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    format!("http://{addr}")
}
