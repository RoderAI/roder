use futures::StreamExt;
use roder_api::inference::{
    HostedWebSearchConfig, InferenceEvent, InstructionBundle, ModelSelection, OutputConfig,
    ReasoningConfig, RuntimeHints,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};

use super::*;
use crate::auth::tests::serve;

fn request(reasoning: Option<&str>) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(PROVIDER_RODER_CLOUD.to_string(), "vendor/model"),
        instructions: InstructionBundle {
            system: Some("Be brief".to_string()),
            developer: None,
            developer_context: None,
        },
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("Weather?"))],
        tools: vec![ToolSpec {
            name: "weather".into(),
            description: "Get weather".into(),
            parameters: json!({"type":"object","properties":{"city":{"type":"string"}}}),
        }],
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig {
            enabled: reasoning.is_some(),
            level: reasoning.map(str::to_string),
        },
        output: OutputConfig::default(),
        runtime: RuntimeHints {
            hosted_web_search: HostedWebSearchConfig {
                mode: HostedWebSearchMode::Cached,
            },
            auto_compact_token_limit: Some(1000),
            service_tier: Some("ultrafast".into()),
            ..RuntimeHints::default()
        },
        metadata: Value::Null,
    }
}

fn engine(url: &str, key: Option<&str>) -> RoderCloudEngine {
    let key = key.map(str::to_string);
    RoderCloudEngine::new(Arc::new(move || key.clone()), None, Some(url.to_string()))
}

async fn turn(
    engine: &RoderCloudEngine,
    request: AgentInferenceRequest,
) -> anyhow::Result<Vec<InferenceEvent>> {
    let ctx = InferenceTurnContext {
        thread_id: "thread-1",
        turn_id: "turn-1",
        tool_executor: None,
    };
    let events = engine.stream_turn(ctx, request).await?;
    events.collect::<Vec<_>>().await.into_iter().collect()
}

fn sse(events: &[Value]) -> String {
    let event = |e: &Value| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap());
    events.iter().map(event).collect()
}

#[tokio::test]
async fn a_turn_streams_text_and_tool_calls() {
    let call = json!({"id":"fc_1","type":"function_call","call_id":"call_1","name":"weather","arguments":"{\"city\":\"Paris\"}","status":"completed"});
    let body = sse(&[
        json!({"type":"response.created","response":{"id":"resp_1","status":"in_progress","output":[]}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":"msg_1","type":"message","role":"assistant","status":"in_progress","content":[]}}),
        json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"Let me "}),
        json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"look."}),
        json!({"type":"response.output_item.added","output_index":1,"item":{"id":"fc_1","type":"function_call","call_id":"call_1","name":"weather","arguments":"","status":"in_progress"}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":1,"delta":"{\"city\":\"Paris\"}"}),
        json!({"type":"response.output_item.done","output_index":1,"item":call}),
        json!({"type":"response.completed","response":{"id":"resp_1","status":"completed","output":[call],"usage":{"input_tokens":10,"output_tokens":5,"total_tokens":15}}}),
    ]);
    let (url, seen) = serve(vec![(200, body)]).await;
    let events = turn(&engine(&url, Some("roder_k")), request(None))
        .await
        .unwrap();
    let text: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::MessageDelta(delta) => Some(delta.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, ["Let me ", "look."], "text arrives in pieces");
    let call = events.iter().find_map(|event| match event {
        InferenceEvent::ToolCallCompleted(call) => Some(call),
        _ => None,
    });
    let call = call.expect("a tool call");
    assert_eq!(
        (call.id.as_str(), call.name.as_str()),
        ("call_1", "weather")
    );

    let sent = seen.lock().unwrap()[0].clone();
    let (head, body) = sent.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /v1/responses"));
    assert!(head.to_ascii_lowercase().contains("bearer roder_k"));
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["stream"], true);
    assert_eq!(body["store"], false);
    assert_eq!(body["prompt_cache_key"], "thread-1");
    assert_eq!(body["service_tier"], "ultrafast");
    assert_eq!(
        body["tools"].as_array().unwrap().len(),
        1,
        "no hosted search"
    );
    assert_eq!(body["tools"][0]["name"], "weather");
    for field in ["reasoning", "include", "context_management"] {
        assert!(body.get(field).is_none(), "{field} was sent");
    }
}

#[test]
fn reasoning_is_sent_only_when_chosen() {
    let dialect = RoderCloudDialect {
        web_url: DEFAULT_WEB_URL.into(),
    };
    let mut body = json!({});
    dialect.apply_reasoning(&request(Some("none")), &mut body);
    assert_eq!(body, json!({}));
    dialect.apply_reasoning(&request(Some("high")), &mut body);
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(body["include"][0], "reasoning.encrypted_content");
}

#[tokio::test]
async fn errors_say_what_to_do() {
    let error = |code: &str| json!({"error":{"code":code,"message":"No"}}).to_string();
    let (url, _) = serve(vec![
        (402, error("insufficient_credit")),
        (401, error("invalid_api_key")),
    ])
    .await;
    let signed_in = engine(&url, Some("roder_k"));
    let unpaid = turn(&signed_in, request(None)).await.unwrap_err();
    assert!(
        unpaid.to_string().contains(&format!("{url}/inference")),
        "{unpaid:#}"
    );
    let expired = turn(&signed_in, request(None)).await.unwrap_err();
    assert!(expired.to_string().contains("auth login"), "{expired:#}");
    let nobody = turn(&engine(&url, None), request(None)).await.unwrap_err();
    assert!(nobody.to_string().contains("Sign in"), "{nobody:#}");
}

#[test]
fn the_key_is_read_on_every_call() {
    let key = Arc::new(std::sync::Mutex::new(None));
    let source = key.clone();
    let engine =
        RoderCloudEngine::new(Arc::new(move || source.lock().unwrap().clone()), None, None);
    assert_eq!(engine.base_url, "https://roder.cloud/v1");
    assert_eq!(engine.metadata().auth_configured, Some(false));
    *key.lock().unwrap() = Some("roder_k".to_string());
    assert_eq!(engine.metadata().auth_configured, Some(true));
}
