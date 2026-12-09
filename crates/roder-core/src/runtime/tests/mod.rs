use super::*;
use futures::stream;
use roder_api::catalog::{
    PROVIDER_MOCK, REASONING_HIGH, REASONING_LOW, REASONING_MEDIUM, REASONING_MINIMAL,
    REASONING_NONE, REASONING_XHIGH,
};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{
    CompletionMetadata, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceTurnContext, MessageDelta, ModelDescriptor,
    ModelInstructionOverlay, ModelProfileReasoning, ModelSchemaPolicy, ReasoningEffortDescriptor,
};
use roder_api::inference_routing::{
    InferenceRouter, InferenceRoutingContext, InferenceRoutingDecision, InferenceRoutingOutcome,
};
use roder_api::thread::ThreadStoreFactory;
use roder_api::tools::{ToolContributor, ToolExecutor, ToolSpec};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use std::sync::Mutex as StdMutex;

mod allowlists_and_swarm;
mod compaction_and_budget;
mod compaction_calibration;
mod custom_provider_window;
mod eval_and_deadlines;
mod eval_engines;
mod full_output_spill;
mod modes_and_external;
mod profiles_and_instructions;
mod reasoning_and_routing;
mod routing_capture;
mod speed_and_deadlines;
mod test_engines;
mod todo_continuation;
mod turn_meter;

use eval_engines::*;
use test_engines::*;

fn test_workspace() -> String {
    std::env::current_dir().unwrap().display().to_string()
}

fn test_model_profile(model: &str) -> ModelHarnessProfile {
    test_model_profile_for_provider(roder_api::catalog::PROVIDER_OPENAI, model)
}

fn test_model_profile_for_provider(provider: &str, model: &str) -> ModelHarnessProfile {
    ModelHarnessProfile {
        backend: roder_api::BACKEND_RODER.to_string(),
        provider: provider.to_string(),
        model: model.to_string(),
        edit_tool: Some(EDIT_TOOL_EDIT.to_string()),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::IntuitiveContext,
        reasoning: ModelProfileReasoning {
            orientation: Some(REASONING_LOW.to_string()),
            execution: Some(REASONING_LOW.to_string()),
            verification: Some(REASONING_LOW.to_string()),
            recovery: Some(REASONING_LOW.to_string()),
        },
        parallel_tool_calls: Some(false),
        auto_compact_token_limit: Some(123_000),
    }
}

async fn captured_profile_request(cfg: RuntimeConfig) -> AgentInferenceRequest {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingProviderEngine {
        provider_id: cfg.default_provider.clone(),
        request: captured.clone(),
    }));
    builder.tool_contributor(Arc::new(ProfileToolContributor));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), cfg).unwrap());
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-model-profile".to_string(),
            message: "use profile knobs".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle {
                system: None,
                developer: Some("base developer".to_string()),
                developer_context: None,
            },
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    captured.lock().unwrap().clone().unwrap()
}

fn runtime_test_workspace(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("roder-runtime-{name}-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

async fn captured_thread_override_request(
    runtime: &Arc<Runtime>,
    requests: &Arc<StdMutex<Vec<AgentInferenceRequest>>>,
    tool_allowlist: Vec<String>,
    developer_instructions: Option<String>,
    external_tools: Vec<ToolSpec>,
) -> AgentInferenceRequest {
    let thread_id = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Thread overrides".to_string()),
            workspace: test_workspace(),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist,
            service_tier: None,
            developer_instructions,
            external_tools,
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id,
            message: "hello".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: crate::default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    requests.lock().unwrap().pop().expect("captured request")
}

fn runtime_with_edit_allowlist(
    requests: &Arc<StdMutex<Vec<AgentInferenceRequest>>>,
    thread_root: &std::path::Path,
) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SwitchCaptureEngine {
        requests: requests.clone(),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.to_path_buf(),
    }));
    builder.tool_contributor(Arc::new(ProfileToolContributor));
    Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "gpt-5.5".to_string(),
                tool_allowlist: vec!["edit".to_string()],
                model_profiles: std::collections::HashMap::from([(
                    ModelRef::roder(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
                    test_model_profile_for_provider(roder_api::catalog::PROVIDER_MOCK, "gpt-5.5"),
                )]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    )
}
