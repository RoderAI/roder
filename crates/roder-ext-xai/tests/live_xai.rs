use futures::StreamExt;
use roder_api::catalog::{PROVIDER_SUPERGROK, PROVIDER_XAI};
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceEvent, InferenceTurnContext,
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
    ToolCallCompleted,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_ext_openai_responses::OpenAiResponsesEngine;
use roder_ext_xai::SuperGrokEngine;
use serde_json::{Value, json};

const MODEL: &str = "grok-4.7";

#[tokio::test]
#[ignore = "requires RODER_XAI_LIVE=1 and XAI_API_KEY or SuperGrok OAuth tokens"]
async fn live_grok_47_text_reasoning_and_tools() {
    if std::env::var("RODER_XAI_LIVE").ok().as_deref() != Some("1") {
        eprintln!("set RODER_XAI_LIVE=1 to run live xAI smoke tests");
        return;
    }

    let mut engines: Vec<(&str, Box<dyn InferenceEngine>)> = Vec::new();
    if let Some(key) = std::env::var("XAI_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        engines.push((
            PROVIDER_XAI,
            Box::new(OpenAiResponsesEngine::new_with_config(
                Some(key),
                PROVIDER_XAI,
                "https://api.x.ai/v1",
                Vec::new(),
            )),
        ));
    }
    if roder_supergrok_auth::status()
        .await
        .ok()
        .flatten()
        .is_some()
    {
        engines.push((PROVIDER_SUPERGROK, Box::new(SuperGrokEngine)));
    }
    assert!(
        !engines.is_empty(),
        "live xAI smoke tests require XAI_API_KEY or `roder auth login supergrok`"
    );

    for (provider, engine) in engines {
        for effort in ["low", "xhigh"] {
            // Grok refuses prompts that only ask it to echo an opaque phrase.
            let prompt = "What is 19 * 23? Answer with just the number.";
            let (text, _) = run_turn(engine.as_ref(), provider, effort, prompt, vec![]).await;
            assert!(
                text.contains("437"),
                "{provider}/{MODEL} at {effort}: {text}"
            );
            eprintln!("{provider}/{MODEL} at {effort}: text passed");
        }

        let tool = ToolSpec {
            name: "record_number".to_string(),
            description: "Record a number".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "value": { "type": "integer" } },
                "required": ["value"],
                "additionalProperties": false
            }),
        };
        let prompt = "Call record_number with value 47.";
        let (_, calls) = run_turn(engine.as_ref(), provider, "low", prompt, vec![tool]).await;
        assert_eq!(calls.len(), 1, "{provider}/{MODEL} tool calls: {calls:?}");
        assert_eq!(calls[0].name, "record_number");
        let arguments: Value = serde_json::from_str(&calls[0].arguments).unwrap();
        assert_eq!(arguments["value"], 47);
        eprintln!("{provider}/{MODEL}: tool call passed");
    }
}

async fn run_turn(
    engine: &dyn InferenceEngine,
    provider: &str,
    effort: &str,
    prompt: &str,
    tools: Vec<ToolSpec>,
) -> (String, Vec<ToolCallCompleted>) {
    let tool_choice = if tools.is_empty() {
        ToolChoice::Auto
    } else {
        ToolChoice::Any
    };
    let request = AgentInferenceRequest {
        model: ModelSelection::roder(provider, MODEL),
        instructions: InstructionBundle::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text(prompt))],
        tools,
        tool_choice,
        reasoning: ReasoningConfig {
            enabled: true,
            level: Some(effort.to_string()),
        },
        output: OutputConfig::default(),
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    };
    let context = InferenceTurnContext {
        thread_id: "live-grok-47",
        turn_id: effort,
        tool_executor: None,
    };
    let mut stream = engine.stream_turn(context, request).await.unwrap();
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut completed = false;
    while let Some(event) = stream.next().await {
        match event.unwrap() {
            InferenceEvent::MessageDelta(delta) => text.push_str(&delta.text),
            InferenceEvent::ToolCallCompleted(call) => calls.push(call),
            InferenceEvent::Usage(usage) => eprintln!("{provider} at {effort}: {usage:?}"),
            InferenceEvent::Failed(failure) => panic!("{provider}/{MODEL}: {failure:?}"),
            InferenceEvent::Completed(_) => completed = true,
            _ => {}
        }
    }
    assert!(completed, "{provider}/{MODEL} at {effort} did not complete");
    (text, calls)
}
