#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::events::EventEnvelope;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::*;
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_core::{Runtime, RuntimeConfig, StartTurnRequest, default_instructions};
use serde_json::json;

pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("roder-test-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn turn_request(thread_id: &str, message: &str) -> StartTurnRequest {
    StartTurnRequest {
        thread_id: thread_id.to_string(),
        message: message.to_string(),
        images: Vec::new(),
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        workspace: std::env::current_dir().unwrap().display().to_string(),
        instructions: default_instructions(),
        developer_context: None,
        task_ledger_required: false,
        service_tier_override: None,
    }
}

pub fn mock_config(model: &str) -> RuntimeConfig {
    RuntimeConfig {
        default_provider: PROVIDER_MOCK.to_string(),
        default_model: model.to_string(),
        ..RuntimeConfig::default()
    }
}

pub fn build_runtime(
    engine: Arc<dyn InferenceEngine>,
    contributors: Vec<Arc<dyn ToolContributor>>,
    config: RuntimeConfig,
) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    for contributor in contributors {
        builder.tool_contributor(contributor);
    }
    Arc::new(Runtime::new(builder.build().unwrap(), config).unwrap())
}

pub fn tool_call_event(id: &str, name: &str, arguments: &str) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
        id: id.to_string(),
        name: name.to_string(),
        arguments: arguments.to_string(),
    }))
}

pub fn delta_event(text: &str, phase: Option<&str>) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::MessageDelta(MessageDelta {
        text: text.to_string(),
        phase: phase.map(str::to_string),
    }))
}

pub fn completed_event(
    stop_reason: Option<&str>,
    response_id: Option<&str>,
) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::Completed(CompletionMetadata {
        stop_reason: stop_reason.map(str::to_string),
        provider_response_id: response_id.map(str::to_string),
    }))
}

pub fn final_text_round(
    text: &str,
    phase: Option<&str>,
    response_id: Option<&str>,
) -> Vec<anyhow::Result<InferenceEvent>> {
    vec![
        delta_event(text, phase),
        completed_event(Some("stop"), response_id),
    ]
}

type StreamHandler = Box<
    dyn Fn(
            &InferenceTurnContext<'_>,
            &AgentInferenceRequest,
            usize,
        ) -> anyhow::Result<Vec<anyhow::Result<InferenceEvent>>>
        + Send
        + Sync,
>;

/// Reusable test inference engine that records requests and delegates round
/// responses to a closure.
pub struct CallbackEngine {
    provider_id: String,
    pub requests: Mutex<Vec<AgentInferenceRequest>>,
    handler: StreamHandler,
}

impl CallbackEngine {
    pub fn new(
        handler: impl Fn(
            &InferenceTurnContext<'_>,
            &AgentInferenceRequest,
            usize,
        ) -> anyhow::Result<Vec<anyhow::Result<InferenceEvent>>>
        + Send
        + Sync
        + 'static,
    ) -> Arc<Self> {
        Self::for_provider(PROVIDER_MOCK, handler)
    }

    pub fn for_provider(
        provider_id: impl Into<String>,
        handler: impl Fn(
            &InferenceTurnContext<'_>,
            &AgentInferenceRequest,
            usize,
        ) -> anyhow::Result<Vec<anyhow::Result<InferenceEvent>>>
        + Send
        + Sync
        + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            provider_id: provider_id.into(),
            requests: Mutex::new(Vec::new()),
            handler: Box::new(handler),
        })
    }

    pub fn recorded_requests(&self) -> Vec<AgentInferenceRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl InferenceEngine for CallbackEngine {
    fn id(&self) -> InferenceEngineId {
        self.provider_id.clone()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let turn = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.clone());
            requests.len()
        };
        let events = (self.handler)(&ctx, &request, turn)?;
        Ok(Box::pin(stream::iter(events)))
    }
}

pub struct StaticToolContributor {
    id: &'static str,
    tools: Vec<Arc<dyn ToolExecutor>>,
}

impl StaticToolContributor {
    pub fn new(id: &'static str, tools: Vec<Arc<dyn ToolExecutor>>) -> Arc<Self> {
        Arc::new(Self { id, tools })
    }
}

impl ToolContributor for StaticToolContributor {
    fn id(&self) -> ToolProviderId {
        self.id.to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        for tool in &self.tools {
            registry.register(Arc::clone(tool))?;
        }
        Ok(())
    }
}

pub struct NamedNoopTool(pub &'static str);

#[async_trait::async_trait]
impl ToolExecutor for NamedNoopTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.0.to_string(),
            description: format!("{} tool", self.0),
            parameters: json!({ "type": "object" }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: String::new(),
            data: json!({}),
            is_error: false,
        })
    }
}

pub async fn wait_for_completed(
    events: &mut tokio::sync::broadcast::Receiver<EventEnvelope>,
    thread_id: &str,
) {
    wait_for_kind(events, thread_id, "turn.completed").await;
}

pub async fn wait_for_kind(
    events: &mut tokio::sync::broadcast::Receiver<EventEnvelope>,
    thread_id: &str,
    kind: &str,
) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if event.kind == kind && event.thread_id.as_deref() == Some(thread_id) {
            break;
        }
    }
}

pub fn request_tool_names(request: &AgentInferenceRequest) -> Vec<String> {
    request.tools.iter().map(|tool| tool.name.clone()).collect()
}
