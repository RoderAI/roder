use anyhow::Result;
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::Event;
use serde_json::json;

pub fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("mock", "test"),
        instructions: Default::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("look up"))],
        tools: vec![ToolSpec {
            name: "lookup".into(),
            description: "lookup".into(),
            parameters: json!({"type":"object"}),
        }],
        tool_choice: ToolChoice::Auto,
        reasoning: Default::default(),
        output: Default::default(),
        runtime: Default::default(),
        metadata: Default::default(),
    }
}

pub fn response(revision: i64) -> Result<Event> {
    Ok(serde_json::from_value(match revision {
        0 => json!({"inference":[
            {"ToolCallCompleted":{"id":"a","name":"lookup","arguments":"{}"}},
            {"Completed":{"stop_reason":"tool_calls"}}
        ]}),
        1 => json!({"tool":{"id":"a","result":"found","is_error":false}}),
        _ => json!({"inference":[
            {"MessageDelta":{"text":"found"}},
            {"Completed":{"stop_reason":"stop"}}
        ]}),
    })?)
}
