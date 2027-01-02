//! What the engine needs from the program that runs agents.

use async_trait::async_trait;
use roder_api::dynamic_workflows::WorkflowRun;
use roder_api::events::{RoderEvent, ThreadId};
use roder_api::inference::TokenUsage;

use crate::agent::AgentRequest;

#[async_trait]
pub trait WorkflowHost: Send + Sync + 'static {
    async fn start_agent(
        &self,
        run: &WorkflowRun,
        request: &AgentRequest,
    ) -> anyhow::Result<Box<dyn WorkflowAgent>>;

    async fn emit(&self, event: RoderEvent);

    /// Called once when a background run completes, fails, or is stopped.
    async fn finished(&self, run: &WorkflowRun);
}

/// One agent's conversation. Dropping it stops the agent.
#[async_trait]
pub trait WorkflowAgent: Send {
    fn thread_id(&self) -> Option<ThreadId>;
    fn model(&self) -> Option<String>;
    /// Sends a message and waits for the agent's final answer.
    async fn ask(&mut self, message: &str) -> Result<AgentReply, AgentError>;
}

#[derive(Debug, Clone, Default)]
pub struct AgentReply {
    pub text: String,
    pub usage: Option<TokenUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    /// Someone interrupted the agent.
    Cancelled,
    Failed(String),
}
