use super::*;

pub(super) struct MetadataMissingStore;

#[async_trait::async_trait]
impl ThreadStore for MetadataMissingStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "metadata-missing-store".to_string()
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        Ok(metadata)
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        Ok(Vec::new())
    }

    async fn load_thread(&self, _thread_id: &ThreadId) -> anyhow::Result<Option<ThreadSnapshot>> {
        Ok(Some(ThreadSnapshot {
            metadata: None,
            ..ThreadSnapshot::default()
        }))
    }

    async fn append_event(
        &self,
        _thread_id: &ThreadId,
        _envelope: &EventEnvelope,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

pub(super) struct MetadataMissingStoreFactory;

impl ThreadStoreFactory for MetadataMissingStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "metadata-missing-store".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(MetadataMissingStore)
    }
}

pub(super) struct CapturingProviderEngine {
    pub(super) provider_id: String,
    pub(super) request: Arc<StdMutex<Option<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for CapturingProviderEngine {
    fn id(&self) -> String {
        self.provider_id.clone()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            &self.provider_id,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        *self.request.lock().unwrap() = Some(request);
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

pub(super) struct CapturingEngine {
    pub(super) request: Arc<StdMutex<Option<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for CapturingEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        *self.request.lock().unwrap() = Some(request);
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

pub(super) struct RoutingCaptureEngine {
    pub(super) id: &'static str,
    pub(super) models: Vec<ModelDescriptor>,
    pub(super) requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for RoutingCaptureEngine {
    fn id(&self) -> String {
        self.id.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(self.models.clone())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.requests.lock().unwrap().push(request);
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "routed".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

pub(super) struct StaticRouter {
    pub(super) id: &'static str,
    pub(super) decision: InferenceRoutingDecision,
    pub(super) contexts: Arc<StdMutex<Vec<InferenceRoutingContext>>>,
}

#[async_trait::async_trait]
impl InferenceRouter for StaticRouter {
    fn id(&self) -> String {
        self.id.to_string()
    }

    async fn route(
        &self,
        context: InferenceRoutingContext,
    ) -> anyhow::Result<InferenceRoutingDecision> {
        self.contexts.lock().unwrap().push(context);
        Ok(self.decision.clone())
    }
}

pub(super) fn routing_test_model(id: &str, supported_reasoning: &[&str]) -> ModelDescriptor {
    ModelDescriptor {
        id: id.to_string(),
        name: id.to_string(),
        context_window: Some(128_000),
        default_reasoning: supported_reasoning
            .first()
            .map(|effort| (*effort).to_string()),
        supported_reasoning: supported_reasoning
            .iter()
            .map(|effort| ReasoningEffortDescriptor {
                effort: (*effort).to_string(),
                description: format!("{effort} reasoning"),
            })
            .collect(),
    }
}

pub(super) struct SwitchCaptureEngine {
    pub(super) requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for SwitchCaptureEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.requests.lock().unwrap().push(request);
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

pub(super) struct DeadlineEngine;

#[async_trait::async_trait]
impl InferenceEngine for DeadlineEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        Ok(Box::pin(stream::once(async {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "too late".to_string(),
                phase: None,
            }))
        })))
    }
}

pub(super) struct WriteFileContributor;

impl ToolContributor for WriteFileContributor {
    fn id(&self) -> String {
        "test-write".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(WriteFileTool))
    }
}

pub(super) struct WriteFileTool;

#[async_trait::async_trait]
impl ToolExecutor for WriteFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".to_string(),
            description: "Write a test file.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let path = call
            .arguments
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("src/lib.rs");
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: format!("wrote {path}"),
            data: serde_json::json!({ "path": path }),
            is_error: false,
        })
    }
}

pub(super) struct ProfileToolContributor;

impl ToolContributor for ProfileToolContributor {
    fn id(&self) -> String {
        "profile-tools".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        for name in ["apply_patch", "edit", "multi_edit", "write_file"] {
            registry.register(Arc::new(ProfileTool {
                name: name.to_string(),
            }))?;
        }
        Ok(())
    }
}

pub(super) struct ProfileTool {
    pub(super) name: String,
}

#[async_trait::async_trait]
impl ToolExecutor for ProfileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.clone(),
            description: format!("{} test tool", self.name),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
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
            text: "ok".to_string(),
            data: serde_json::json!({}),
            is_error: false,
        })
    }
}

pub(super) struct ToolThenStopEngine {
    pub(super) calls: StdMutex<u32>,
}

#[async_trait::async_trait]
impl InferenceEngine for ToolThenStopEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        let events = match *calls {
            1 => vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "write-1".to_string(),
                    name: "write_file".to_string(),
                    arguments: serde_json::json!({
                        "path": "src/lib.rs",
                        "content": "pub fn answer() -> u8 { 42 }\n"
                    })
                    .to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_use".to_string()),
                    provider_response_id: None,
                })),
            ],
            _ => vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: "final".to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("end_turn".to_string()),
                    provider_response_id: None,
                })),
            ],
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

pub(super) struct SegmentedTextEngine;

#[async_trait::async_trait]
impl InferenceEngine for SegmentedTextEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let delta = |text: &str| {
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: text.to_string(),
                phase: None,
            }))
        };
        let segment = |text: &str| {
            Ok(InferenceEvent::OutputItemCompleted(serde_json::json!({
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": text }],
            })))
        };
        Ok(Box::pin(stream::iter(vec![
            delta("Checking."),
            segment("Checking."),
            delta("Checking."),
            segment("Checking."),
            delta("Done."),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("end_turn".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}
