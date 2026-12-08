use std::sync::{Arc, Mutex};

use futures::stream;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::events::RoderEvent;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, HostedWebSearchConfig, InferenceCapabilities,
    InferenceEngine, InferenceEvent, InferenceEventStream, InferenceProviderContext,
    InferenceTurnContext, MessageDelta, ModelDescriptor, RuntimeProfile, ToolCallCompleted,
};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec,
};
use roder_core::{
    Runtime, RuntimeConfig, RuntimeReliabilityConfig, StartTurnRequest, default_instructions,
};
use serde_json::json;

const SUCCEEDING_ROUNDS: usize = 1_030;

#[tokio::test]
async fn succeeding_tool_rounds_have_no_hardcoded_1024_ceiling() {
    let mut builder = ExtensionRegistryBuilder::new();
    let requests = Arc::new(Mutex::new(0usize));
    builder.inference_engine(Arc::new(SucceedingRoundsEngine {
        requests: Arc::clone(&requests),
        tool_rounds: SUCCEEDING_ROUNDS,
    }));
    builder.tool_contributor(Arc::new(OkToolContributor));

    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                hosted_web_search: HostedWebSearchConfig::disabled(),
                runtime_profile: RuntimeProfile::Eval,
                policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
                reliability: RuntimeReliabilityConfig::default(),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut events = runtime.subscribe_events();
    let thread_id = "thread-unbounded-succeeding-rounds";

    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.to_string(),
            message: "keep working while tools succeed".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: std::env::current_dir().unwrap().display().to_string(),
            instructions: default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(30), events.recv())
            .await
            .unwrap()
            .unwrap();
        match &envelope.event {
            RoderEvent::ReliabilityLimitRecorded(event) if event.context.thread_id == thread_id => {
                panic!("unexpected reliability limit: {event:?}");
            }
            RoderEvent::TurnFailed(failed) if failed.thread_id == thread_id => {
                panic!("turn unexpectedly failed: {failed:?}");
            }
            RoderEvent::TurnCompleted(completed) if completed.thread_id == thread_id => break,
            _ => {}
        }
    }

    assert_eq!(*requests.lock().unwrap(), SUCCEEDING_ROUNDS + 1);
}

#[tokio::test]
async fn eval_turn_completes_when_verification_tool_is_not_advertised() {
    let mut builder = ExtensionRegistryBuilder::new();
    let requests = Arc::new(Mutex::new(0usize));
    builder.inference_engine(Arc::new(WriteThenFinishEngine {
        requests: Arc::clone(&requests),
    }));
    builder.tool_contributor(Arc::new(WriteFileToolContributor));

    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                hosted_web_search: HostedWebSearchConfig::disabled(),
                runtime_profile: RuntimeProfile::Eval,
                policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
                reliability: RuntimeReliabilityConfig::default(),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut events = runtime.subscribe_events();
    let thread_id = "thread-eval-without-verification-tool";

    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.to_string(),
            message: "edit a file and finish".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: std::env::current_dir().unwrap().display().to_string(),
            instructions: default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        match &envelope.event {
            RoderEvent::VerificationRequired(event) if event.thread_id == thread_id => {
                panic!("verification gate should not block without verification_review: {event:?}");
            }
            RoderEvent::TurnFailed(failed) if failed.thread_id == thread_id => {
                panic!("turn unexpectedly failed: {failed:?}");
            }
            RoderEvent::TurnCompleted(completed) if completed.thread_id == thread_id => break,
            _ => {}
        }
    }

    assert_eq!(*requests.lock().unwrap(), 2);
}

struct WriteThenFinishEngine {
    requests: Arc<Mutex<usize>>,
}

#[async_trait::async_trait]
impl InferenceEngine for WriteThenFinishEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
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
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut requests = self.requests.lock().unwrap();
        *requests += 1;
        if *requests == 1 {
            return Ok(Box::pin(stream::iter(vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "call-write-1".to_string(),
                    name: "write_file".to_string(),
                    arguments: "{}".to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".to_string()),
                    provider_response_id: None,
                })),
            ])));
        }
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

struct WriteFileToolContributor;

impl ToolContributor for WriteFileToolContributor {
    fn id(&self) -> ToolProviderId {
        "test-write-file-tool".to_string()
    }

    fn contribute(&self, registry: &mut roder_api::tools::ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(WriteFileTool))
    }
}

struct WriteFileTool;

#[async_trait::async_trait]
impl ToolExecutor for WriteFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".to_string(),
            description: "Simulates a code edit".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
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
            text: "wrote file".to_string(),
            data: json!({ "path": "src/lib.rs" }),
            is_error: false,
        })
    }
}

struct SucceedingRoundsEngine {
    requests: Arc<Mutex<usize>>,
    tool_rounds: usize,
}

#[async_trait::async_trait]
impl InferenceEngine for SucceedingRoundsEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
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
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut requests = self.requests.lock().unwrap();
        *requests += 1;
        let current = *requests;
        if current <= self.tool_rounds {
            return Ok(Box::pin(stream::iter(vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: format!("call-{current}"),
                    name: "ok_tool".to_string(),
                    arguments: "{}".to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".to_string()),
                    provider_response_id: None,
                })),
            ])));
        }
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

struct OkToolContributor;

impl ToolContributor for OkToolContributor {
    fn id(&self) -> ToolProviderId {
        "test-ok-tool".to_string()
    }

    fn contribute(&self, registry: &mut roder_api::tools::ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(OkTool))
    }
}

struct OkTool;

#[async_trait::async_trait]
impl ToolExecutor for OkTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ok_tool".to_string(),
            description: "Always succeeds".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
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
            data: json!({ "ok": true }),
            is_error: false,
        })
    }
}
