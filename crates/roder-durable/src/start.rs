use crate::State;
use anyhow::{Result, ensure};
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use serde::Deserialize;

/// Shared input for the native CLI and Worker distribution.
#[derive(Deserialize)]
pub struct Start {
    model: ModelSelection,
    prompt: String,
    #[serde(default)]
    tools: Vec<ToolSpec>,
}

impl Start {
    pub fn request(self) -> Result<AgentInferenceRequest> {
        ensure!(!self.prompt.trim().is_empty(), "empty prompt");
        Ok(AgentInferenceRequest {
            model: self.model,
            instructions: Default::default(),
            transcript: vec![TranscriptItem::UserMessage(UserMessage::text(self.prompt))],
            tool_choice: if self.tools.is_empty() {
                ToolChoice::None
            } else {
                ToolChoice::Auto
            },
            tools: self.tools,
            reasoning: Default::default(),
            output: Default::default(),
            runtime: Default::default(),
            metadata: Default::default(),
        })
    }
}

pub(crate) fn initial_state(request: &AgentInferenceRequest) -> Result<State> {
    ensure!(
        request.instructions.developer_context.is_none(),
        "volatile developer context cannot be persisted"
    );
    let allowed = request
        .tools
        .iter()
        .filter(|tool| match &request.tool_choice {
            ToolChoice::None => false,
            ToolChoice::Specific(name) => name == &tool.name,
            _ => true,
        })
        .map(|tool| tool.name.clone())
        .collect::<std::collections::HashSet<_>>();
    Ok(State {
        round: 0,
        pending: Default::default(),
        outcome: None,
        allowed: allowed.into(),
    })
}
