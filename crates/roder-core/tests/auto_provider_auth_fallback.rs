use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::stream;
use roder_api::events::RoderEvent;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId};
use roder_api::inference::*;
use roder_api::inference_routing::{InferenceRoutingOutcome, ModelSelectionMode};
use roder_core::inference_routing::RuntimeInferenceRouterConfig;
use roder_core::{
    CreateThreadRequest, Runtime, RuntimeConfig, StartTurnRequest, default_instructions,
};
use roder_ext_inference_router::{
    LOCAL_INFERENCE_ROUTER_ID, LocalInferenceRouterConfig, LocalInferenceRouterExtension,
};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

struct MultiModelEngine {
    id: &'static str,
    models: Vec<&'static str>,
    fail_auth: bool,
    calls: AtomicUsize,
}

impl MultiModelEngine {
    fn new(id: &'static str, models: Vec<&'static str>, fail_auth: bool) -> Arc<Self> {
        Arc::new(Self {
            id,
            models,
            fail_auth,
            calls: AtomicUsize::new(0),
        })
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl InferenceEngine for MultiModelEngine {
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
        Ok(self
            .models
            .iter()
            .map(|id| ModelDescriptor {
                id: (*id).to_string(),
                name: (*id).to_string(),
                context_window: Some(1_000_000),
                default_reasoning: Some("high".to_string()),
                supported_reasoning: ["high", "xhigh"]
                    .into_iter()
                    .map(|effort| ReasoningEffortDescriptor {
                        effort: effort.to_string(),
                        description: effort.to_string(),
                    })
                    .collect(),
            })
            .collect())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_auth {
            return Ok(Box::pin(stream::iter(vec![Ok(InferenceEvent::Failed(
                InferenceFailure {
                    message: "Failed to authenticate. API Error: 401 OAuth session expired.".into(),
                },
            ))])));
        }
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "completed by healthy provider".into(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("end_turn".into()),
                provider_response_id: None,
            })),
        ])))
    }
}

#[tokio::test]
async fn auth_failure_excludes_entire_provider_in_single_fallback_hop() {
    let expired_claude = MultiModelEngine::new(
        "claude-code",
        vec![
            "claude-fable-5-2",
            "claude-opus-5-5",
            "claude-fable-5-1",
            "claude-sonnet-5-5",
        ],
        true,
    );
    let healthy_codex = MultiModelEngine::new("codex", vec!["gpt-6.2-astra"], false);

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(expired_claude.clone());
    builder.inference_engine(healthy_codex.clone());
    let thread_root =
        std::env::temp_dir().join(format!("roder-auth-fallback-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    builder
        .install(LocalInferenceRouterExtension::new(
            LocalInferenceRouterConfig::auto_frontier(
                "claude-code".into(),
                "claude-fable-5-2".into(),
            ),
        ))
        .unwrap();

    let workspace = std::env::temp_dir().to_string_lossy().into_owned();
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: "claude-code".into(),
                default_model: "claude-fable-5-2".into(),
                reasoning: Some("xhigh".into()),
                runtime_profile: RuntimeProfile::NonInteractive,
                policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
                inference_router: RuntimeInferenceRouterConfig {
                    enabled: true,
                    router_id: Some(LOCAL_INFERENCE_ROUTER_ID.into()),
                },
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );

    let mut events = runtime.subscribe_events();
    let thread = runtime
        .create_thread_with(CreateThreadRequest {
            service_tier: None,
            title: Some("auth-fallback-test".into()),
            workspace: workspace.clone(),
            workspace_id: None,
            root_id: None,
            provider: Some("claude-code".into()),
            model: Some("claude-fable-5-2".into()),
            selection_mode: Some(ModelSelectionMode::auto(
                "local:auto",
                LOCAL_INFERENCE_ROUTER_ID,
                "Auto (Frontier)",
                ModelSelection::roder("claude-code", "claude-fable-5-2"),
                None,
                Some("xhigh".into()),
            )),
            tool_allowlist: Vec::new(),
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap();

    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread.thread_id.clone(),
            message: "Migrate the database schema cleanly".into(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace,
            instructions: default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();

    let mut saw_fallback = false;
    while let Ok(env) = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await
    {
        match env.unwrap().event {
            RoderEvent::InferenceRoutingDecision(dec)
                if dec.decision.outcome == InferenceRoutingOutcome::Fallback =>
            {
                saw_fallback = true;
                assert_eq!(dec.selected_selection.provider, "codex");
                assert_eq!(dec.selected_selection.model, "gpt-6.2-astra");
            }
            RoderEvent::TurnCompleted(_) => break,
            RoderEvent::TurnFailed(failed) => panic!("unexpected TurnFailed: {}", failed.error),
            _ => {}
        }
    }

    assert!(saw_fallback, "expected fallback event on auth expiry");
    assert_eq!(
        expired_claude.call_count(),
        1,
        "must not retry sibling models on an auth-expired provider"
    );
    assert_eq!(healthy_codex.call_count(), 1);
    let _ = std::fs::remove_dir_all(&thread_root);
}
