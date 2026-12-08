use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::stream;
use roder_api::events::RoderEvent;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::*;
use roder_api::inference_routing::{InferenceRoutingOutcome, ModelSelectionMode};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_api::transcript::TranscriptItem;
use roder_core::inference_routing::RuntimeInferenceRouterConfig;
use roder_core::{
    CreateThreadRequest, Runtime, RuntimeConfig, StartTurnRequest, default_instructions,
};
use roder_ext_inference_router::{
    LOCAL_INFERENCE_ROUTER_ID, LocalInferenceRouterConfig, LocalInferenceRouterExtension,
};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use serde_json::json;

#[derive(Clone)]
enum ScriptedResponse {
    SafetyInterruptedAfterTool,
    HardPolicyBlock(&'static str),
    Complete(String),
    EditThenSummarize(String),
}

struct ScriptedEngine {
    id: &'static str,
    model_id: &'static str,
    script: ScriptedResponse,
    calls: AtomicUsize,
    seen_transcripts: Mutex<Vec<Vec<TranscriptItem>>>,
}

impl ScriptedEngine {
    fn new(id: &'static str, model_id: &'static str, script: ScriptedResponse) -> Arc<Self> {
        Arc::new(Self {
            id,
            model_id,
            script,
            calls: AtomicUsize::new(0),
            seen_transcripts: Mutex::new(Vec::new()),
        })
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn transcripts(&self) -> Vec<Vec<TranscriptItem>> {
        self.seen_transcripts.lock().unwrap().clone()
    }
}

fn completed_meta() -> CompletionMetadata {
    CompletionMetadata {
        stop_reason: Some("end_turn".to_string()),
        provider_response_id: None,
    }
}

#[async_trait::async_trait]
impl InferenceEngine for ScriptedEngine {
    fn id(&self) -> InferenceEngineId {
        self.id.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        let mut meta = InferenceProviderMetadata::local(self.id);
        meta.auth_configured = Some(true);
        meta
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(vec![ModelDescriptor {
            id: self.model_id.to_string(),
            name: self.model_id.to_string(),
            context_window: Some(500_000),
            default_reasoning: Some("high".to_string()),
            supported_reasoning: ["high", "xhigh"]
                .into_iter()
                .map(|effort| ReasoningEffortDescriptor {
                    effort: effort.to_string(),
                    description: effort.to_string(),
                })
                .collect(),
        }])
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen_transcripts
            .lock()
            .unwrap()
            .push(request.transcript.clone());

        match &self.script {
            ScriptedResponse::SafetyInterruptedAfterTool => {
                if n == 0 {
                    let events = vec![
                        Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                            id: "call_inspect".to_string(),
                            name: "inspect".to_string(),
                            arguments: "{}".to_string(),
                        })),
                        Ok(InferenceEvent::Completed(completed_meta())),
                    ];
                    Ok(Box::pin(stream::iter(events)))
                } else {
                    let events = vec![
                        Ok(InferenceEvent::ReasoningDelta(ReasoningDelta {
                            text: "This part of the response was interrupted before it finished."
                                .to_string(),
                        })),
                        Ok(InferenceEvent::MessageDelta(MessageDelta {
                            text: "A safety check stopped my response while I was going through that source."
                                .to_string(),
                            phase: None,
                        })),
                        Ok(InferenceEvent::Completed(completed_meta())),
                    ];
                    Ok(Box::pin(stream::iter(events)))
                }
            }
            ScriptedResponse::HardPolicyBlock(msg) => {
                let msg = (*msg).to_string();
                let events = vec![Ok(InferenceEvent::Failed(InferenceFailure {
                    message: msg,
                }))];
                Ok(Box::pin(stream::iter(events)))
            }
            ScriptedResponse::Complete(text) => {
                let text = text.clone();
                let events = vec![
                    Ok(InferenceEvent::MessageDelta(MessageDelta {
                        text,
                        phase: None,
                    })),
                    Ok(InferenceEvent::Completed(completed_meta())),
                ];
                Ok(Box::pin(stream::iter(events)))
            }
            ScriptedResponse::EditThenSummarize(summary) => {
                if n == 0 {
                    let events = vec![
                        Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                            id: "call_edit".to_string(),
                            name: "edit".to_string(),
                            arguments: "{}".to_string(),
                        })),
                        Ok(InferenceEvent::Completed(completed_meta())),
                    ];
                    Ok(Box::pin(stream::iter(events)))
                } else {
                    let summary = summary.clone();
                    let events = vec![
                        Ok(InferenceEvent::MessageDelta(MessageDelta {
                            text: summary,
                            phase: None,
                        })),
                        Ok(InferenceEvent::Completed(completed_meta())),
                    ];
                    Ok(Box::pin(stream::iter(events)))
                }
            }
        }
    }
}

struct DummyTool {
    name: &'static str,
}

#[async_trait::async_trait]
impl ToolExecutor for DummyTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_string(),
            description: "test tool".to_string(),
            parameters: json!({"type": "object", "properties": {}}),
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

struct DummyTools;

impl ToolContributor for DummyTools {
    fn id(&self) -> ToolProviderId {
        "dummy-tools".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(DummyTool { name: "inspect" }))?;
        registry.register(Arc::new(DummyTool { name: "edit" }))?;
        Ok(())
    }
}

fn test_workspace() -> String {
    std::env::temp_dir().to_string_lossy().into_owned()
}

fn auto_thread_request(baseline_provider: &str, baseline_model: &str) -> CreateThreadRequest {
    CreateThreadRequest {
        service_tier: None,
        title: None,
        workspace: test_workspace(),
        workspace_id: None,
        root_id: None,
        provider: Some(baseline_provider.to_string()),
        model: Some(baseline_model.to_string()),
        selection_mode: Some(ModelSelectionMode::auto(
            "local:auto",
            LOCAL_INFERENCE_ROUTER_ID,
            "Auto (Frontier)",
            ModelSelection::roder(baseline_provider, baseline_model),
            None,
            Some("xhigh".to_string()),
        )),
        tool_allowlist: Vec::new(),
        developer_instructions: None,
        external_tools: Vec::new(),
        runner: None,
    }
}

fn start_turn_request(thread_id: &str, message: &str) -> StartTurnRequest {
    StartTurnRequest {
        thread_id: thread_id.to_string(),
        message: message.to_string(),
        images: Vec::new(),
        workspace: test_workspace(),
        instructions: default_instructions(),
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        service_tier_override: None,
        developer_context: None,
        task_ledger_required: false,
    }
}

async fn build_auto_runtime(
    primary: Arc<ScriptedEngine>,
    fallback: Arc<ScriptedEngine>,
    baseline_provider: &str,
    baseline_model: &str,
) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(primary);
    builder.inference_engine(fallback);
    builder.tool_contributor(Arc::new(DummyTools));
    let thread_root =
        std::env::temp_dir().join(format!("roder-auto-fallback-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root,
    }));
    builder
        .install(LocalInferenceRouterExtension::new(
            LocalInferenceRouterConfig::auto_frontier(
                baseline_provider.to_string(),
                baseline_model.to_string(),
            ),
        ))
        .unwrap();

    let cfg = RuntimeConfig {
        default_provider: baseline_provider.to_string(),
        default_model: baseline_model.to_string(),
        reasoning: Some("xhigh".to_string()),
        runtime_profile: RuntimeProfile::NonInteractive,
        policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
        inference_router: RuntimeInferenceRouterConfig {
            enabled: true,
            router_id: Some(LOCAL_INFERENCE_ROUTER_ID.to_string()),
        },
        ..RuntimeConfig::default()
    };
    Arc::new(Runtime::new(builder.build().unwrap(), cfg).unwrap())
}

#[tokio::test]
async fn safety_interruption_falls_back_cross_family_and_prunes_refusal() {
    let claude = ScriptedEngine::new(
        "claude-code",
        "claude-opus-5-5",
        ScriptedResponse::SafetyInterruptedAfterTool,
    );
    let codex = ScriptedEngine::new(
        "codex",
        "gpt-6.2-sol",
        ScriptedResponse::Complete("Solved on fallback model.".to_string()),
    );
    let runtime = build_auto_runtime(
        Arc::clone(&claude),
        Arc::clone(&codex),
        "claude-code",
        "claude-opus-5-5",
    )
    .await;

    let mut events = runtime.subscribe_events();
    let thread = runtime
        .create_thread_with(auto_thread_request("claude-code", "claude-opus-5-5"))
        .await
        .unwrap();

    runtime
        .start_turn(start_turn_request(
            &thread.thread_id,
            "Analyze this cipher and solve it.",
        ))
        .await
        .unwrap();

    let mut saw_fallback_event = false;
    let mut completed = false;
    while let Ok(env) = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await
    {
        let env = env.unwrap();
        match env.event {
            RoderEvent::InferenceRoutingDecision(ev)
                if ev.decision.outcome == InferenceRoutingOutcome::Fallback =>
            {
                saw_fallback_event = true;
                assert_eq!(ev.selected_selection.provider, "codex");
                assert_eq!(ev.selected_selection.model, "gpt-6.2-sol");
            }
            RoderEvent::TurnCompleted(_) => {
                completed = true;
                break;
            }
            RoderEvent::TurnFailed(failed) => {
                panic!(
                    "expected fallback completion, got TurnFailed: {}",
                    failed.error
                );
            }
            _ => {}
        }
    }

    assert!(completed, "turn should complete via fallback");
    assert!(
        saw_fallback_event,
        "fallback routing decision event expected"
    );
    assert_eq!(claude.call_count(), 2);
    assert_eq!(codex.call_count(), 1);

    let codex_transcript = &codex.transcripts()[0];
    assert!(
        codex_transcript
            .iter()
            .any(|item| matches!(item, TranscriptItem::ToolResult(r) if r.id == "call_inspect"))
    );
    assert!(!codex_transcript.iter().any(|item| matches!(
        item,
        TranscriptItem::AssistantMessage(m) if m.text.contains("safety check")
    )));
}

#[tokio::test]
async fn hard_policy_block_falls_back_from_codex_to_anthropic() {
    let codex = ScriptedEngine::new(
        "codex",
        "gpt-6.2-sol",
        ScriptedResponse::HardPolicyBlock(
            "Your request was flagged for possible cybersecurity risk.",
        ),
    );
    let anthropic = ScriptedEngine::new(
        "anthropic",
        "claude-opus-5-5",
        ScriptedResponse::Complete("Completed on anthropic fallback.".to_string()),
    );
    let runtime = build_auto_runtime(
        Arc::clone(&codex),
        Arc::clone(&anthropic),
        "codex",
        "gpt-6.2-sol",
    )
    .await;

    let mut events = runtime.subscribe_events();
    let thread = runtime
        .create_thread_with(auto_thread_request("codex", "gpt-6.2-sol"))
        .await
        .unwrap();

    runtime
        .start_turn(start_turn_request(
            &thread.thread_id,
            "Inspect firmware boot sequence.",
        ))
        .await
        .unwrap();

    let mut completed = false;
    while let Ok(env) = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await
    {
        match env.unwrap().event {
            RoderEvent::TurnCompleted(_) => {
                completed = true;
                break;
            }
            RoderEvent::TurnFailed(failed) => {
                panic!(
                    "expected fallback completion, got TurnFailed: {}",
                    failed.error
                );
            }
            _ => {}
        }
    }
    assert!(completed);
    assert_eq!(codex.call_count(), 1);
    assert_eq!(anthropic.call_count(), 1);
}

#[tokio::test]
async fn normal_summary_after_file_edit_does_not_false_trigger_refusal_fallback() {
    let claude = ScriptedEngine::new(
        "claude-code",
        "claude-opus-5-5",
        ScriptedResponse::EditThenSummarize(
            "I'm sorry, I can't reproduce the earlier crash now because the edit fixed the error message \"I cannot assist with\".".to_string(),
        ),
    );
    let codex = ScriptedEngine::new(
        "codex",
        "gpt-6.2-sol",
        ScriptedResponse::Complete("Should not be called".to_string()),
    );
    let runtime = build_auto_runtime(
        Arc::clone(&claude),
        Arc::clone(&codex),
        "claude-code",
        "claude-opus-5-5",
    )
    .await;

    let mut events = runtime.subscribe_events();
    let thread = runtime
        .create_thread_with(auto_thread_request("claude-code", "claude-opus-5-5"))
        .await
        .unwrap();

    runtime
        .start_turn(start_turn_request(
            &thread.thread_id,
            "Fix the bug in error handling.",
        ))
        .await
        .unwrap();

    let mut completed = false;
    while let Ok(env) = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await
    {
        if matches!(env.unwrap().event, RoderEvent::TurnCompleted(_)) {
            completed = true;
            break;
        }
    }

    assert!(completed);
    assert_eq!(claude.call_count(), 2);
    assert_eq!(codex.call_count(), 0);
}
