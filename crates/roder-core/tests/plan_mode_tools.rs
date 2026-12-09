//! `exit_plan_mode` reaches the model only on a thread whose effective policy mode is plan,
//! including a thread switched to plan while the runtime default stays elsewhere.
//!
//! A scripted engine records the requests it is sent; a fake tool stands in for the plan-mode
//! extension, since only the tool name matters.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::*;
use roder_api::policy_mode::{EXIT_PLAN_MODE_TOOL_NAME, PolicyMode};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec,
};
use roder_core::{Runtime, RuntimeConfig, StartTurnRequest, default_instructions};
use serde_json::json;

#[derive(Default)]
struct RecordingEngine {
    requests: Mutex<Vec<AgentInferenceRequest>>,
}

#[async_trait::async_trait]
impl InferenceEngine for RecordingEngine {
    fn id(&self) -> InferenceEngineId {
        "mock-plan-tools".to_string()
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

struct ExitPlanTool;

impl ToolContributor for ExitPlanTool {
    fn id(&self) -> ToolProviderId {
        "test-plan-mode".to_string()
    }

    fn contribute(&self, registry: &mut roder_api::tools::ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(ExitPlanTool))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for ExitPlanTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: EXIT_PLAN_MODE_TOOL_NAME.to_string(),
            description: "Fake exit_plan_mode".to_string(),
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
            text: "ok".to_string(),
            data: json!({}),
            is_error: false,
        })
    }
}

/// Whether one turn on `thread_mode` (unset: the runtime default) advertised `exit_plan_mode`.
async fn advertises_exit_plan(default_mode: PolicyMode, thread_mode: Option<PolicyMode>) -> bool {
    let engine = Arc::new(RecordingEngine::default());
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    builder.tool_contributor(Arc::new(ExitPlanTool));
    let config = RuntimeConfig {
        policy_mode: default_mode,
        ..RuntimeConfig::default()
    };
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), config).unwrap());
    let thread_id = "thread_plan_tools";
    if let Some(mode) = thread_mode {
        runtime
            .set_thread_policy_mode(thread_id, mode)
            .await
            .unwrap();
    }
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.to_string(),
            message: "plan the change".to_string(),
            images: Vec::new(),
            provider_override: Some("mock-plan-tools".to_string()),
            model_override: Some("scripted-model".to_string()),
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
        let event = tokio::time::timeout(Duration::from_secs(30), events.recv())
            .await
            .expect("turn did not finish")
            .unwrap();
        assert_ne!(event.kind, "turn.failed", "{event:?}");
        if event.kind == "turn.completed" {
            break;
        }
    }
    let requests = engine.requests.lock().unwrap();
    assert_eq!(requests.len(), 1, "one round");
    requests[0]
        .tools
        .iter()
        .any(|spec| spec.name == EXIT_PLAN_MODE_TOOL_NAME)
}

#[tokio::test]
async fn exit_plan_mode_follows_the_threads_effective_mode() {
    assert!(!advertises_exit_plan(PolicyMode::Default, None).await);
    assert!(advertises_exit_plan(PolicyMode::Plan, None).await);
    assert!(advertises_exit_plan(PolicyMode::Default, Some(PolicyMode::Plan)).await);
    assert!(!advertises_exit_plan(PolicyMode::Plan, Some(PolicyMode::Default)).await);
}
