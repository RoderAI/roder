use futures::StreamExt;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceEvent, InferenceTurnContext,
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage};
use roder_ext_bedrock::{BEDROCK_PROVIDER_ID, BedrockConfig, BedrockEngine};
use serde_json::json;

fn live_bedrock_enabled() -> bool {
    std::env::var("RODER_LIVE_BEDROCK").ok().as_deref() == Some("1")
}

fn live_model() -> String {
    std::env::var("RODER_BEDROCK_LIVE_MODEL")
        .unwrap_or_else(|_| "global.anthropic.claude-sonnet-4-6".to_string())
}

#[tokio::test]
#[ignore = "requires RODER_LIVE_BEDROCK=1 and AWS credentials"]
async fn live_bedrock_streaming_emits_deltas_and_usage() {
    if !live_bedrock_enabled() {
        eprintln!("set RODER_LIVE_BEDROCK=1 to run live Bedrock tests");
        return;
    }
    let model = live_model();
    let engine = BedrockEngine::new(BedrockConfig::from_env());
    let request = AgentInferenceRequest {
        model: ModelSelection::roder(BEDROCK_PROVIDER_ID, model),
        instructions: InstructionBundle::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text(
            "Reply with three concise bullet points about Rust safety.",
        ))],
        tools: Vec::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig {
            max_tokens: Some(256),
            ..OutputConfig::default()
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    };

    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "live-bedrock",
                turn_id: "1",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap();

    let mut text = String::new();
    let mut usage_seen = false;
    let mut stop_reason = None;
    while let Some(ev) = stream.next().await {
        match ev.unwrap() {
            InferenceEvent::MessageDelta(d) => text.push_str(&d.text),
            InferenceEvent::Usage(u) => {
                assert!(u.prompt_tokens > 0);
                assert!(u.completion_tokens > 0);
                usage_seen = true;
            }
            InferenceEvent::Completed(m) => stop_reason = m.stop_reason,
            InferenceEvent::Failed(f) => panic!("stream failed: {}", f.message),
            _ => {}
        }
    }
    assert!(!text.trim().is_empty(), "empty Bedrock response");
    assert!(usage_seen, "missing Usage event");
    assert_eq!(stop_reason.as_deref(), Some("stop"));
}

#[tokio::test]
#[ignore = "requires RODER_LIVE_BEDROCK=1 and AWS credentials"]
async fn live_bedrock_tool_call_round_trip() {
    if !live_bedrock_enabled() {
        return;
    }
    let model = live_model();
    let engine = BedrockEngine::new(BedrockConfig::from_env());
    let tools = vec![ToolSpec {
        name: "lookup_code".into(),
        description: "Look up a secret verification code".into(),
        parameters: json!({
            "type": "object",
            "properties": { "key": { "type": "string" } },
            "required": ["key"]
        }),
    }];
    let first_req = AgentInferenceRequest {
        model: ModelSelection::roder(BEDROCK_PROVIDER_ID, model.clone()),
        instructions: InstructionBundle {
            system: Some("Always use lookup_code when asked for a verification code.".into()),
            ..InstructionBundle::default()
        },
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text(
            "Look up verification code for key alpha.",
        ))],
        tools: tools.clone(),
        tool_choice: ToolChoice::Any,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig {
            max_tokens: Some(256),
            ..OutputConfig::default()
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    };

    let mut tool_call: Option<ToolCallRecord> = None;
    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "live-bedrock-tool",
                turn_id: "1",
                tool_executor: None,
            },
            first_req,
        )
        .await
        .unwrap();
    while let Some(ev) = stream.next().await {
        if let InferenceEvent::ToolCallCompleted(call) = ev.unwrap() {
            tool_call = Some(ToolCallRecord {
                id: call.id,
                name: call.name,
                arguments: call.arguments,
            });
        }
    }
    let call = tool_call.expect("expected a ToolCallCompleted event");
    assert_eq!(call.name, "lookup_code");

    let second_req = AgentInferenceRequest {
        model: ModelSelection::roder(BEDROCK_PROVIDER_ID, model),
        instructions: InstructionBundle::default(),
        transcript: vec![
            TranscriptItem::UserMessage(UserMessage::text(
                "Look up verification code for key alpha.",
            )),
            TranscriptItem::ToolCall(call.clone()),
            TranscriptItem::ToolResult(ToolResultRecord {
                id: call.id,
                name: Some(call.name),
                result: "CODE-7492".into(),
                display_payload: None,
                is_error: false,
            }),
        ],
        tools,
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig {
            max_tokens: Some(256),
            ..OutputConfig::default()
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    };

    let mut answer = String::new();
    let mut stream2 = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "live-bedrock-tool",
                turn_id: "2",
                tool_executor: None,
            },
            second_req,
        )
        .await
        .unwrap();
    while let Some(ev) = stream2.next().await {
        if let InferenceEvent::MessageDelta(d) = ev.unwrap() {
            answer.push_str(&d.text);
        }
    }
    assert!(answer.contains("7492"), "unexpected final answer: {answer}");
}
