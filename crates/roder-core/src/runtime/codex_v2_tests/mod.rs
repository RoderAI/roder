mod capacity;
mod instructions;
mod mailbox;

use super::codex_v2::{CODEX_V2_MAX_AGENT_DEPTH, CODEX_V2_MAX_RESIDENT_TEAM_THREADS};
use super::*;

use roder_api::catalog::{PROVIDER_CODEX, PROVIDER_MOCK};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{InferenceCapabilities, InferenceEventStream, InferenceProviderContext};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

struct PendingCodexV2Engine {
    started: tokio::sync::mpsc::UnboundedSender<ThreadId>,
}

#[async_trait::async_trait]
impl InferenceEngine for PendingCodexV2Engine {
    fn id(&self) -> String {
        PROVIDER_CODEX.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            PROVIDER_CODEX,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let _ = self.started.send(ctx.thread_id.to_string());
        Ok(Box::pin(futures::stream::pending()))
    }
}

async fn build_codex_v2_runtime(
    test_name: &str,
    engine: Arc<dyn InferenceEngine>,
    default_model: &str,
    reasoning: Option<&str>,
    parent_title: &str,
    parent_provider: &str,
    tool_allowlist: Vec<String>,
) -> (Arc<Runtime>, ThreadId, PathBuf, PathBuf) {
    let suffix = uuid::Uuid::new_v4();
    let thread_root =
        std::env::temp_dir().join(format!("roder-codex-v2-{test_name}-threads-{suffix}"));
    let team_root = std::env::temp_dir().join(format!("roder-codex-v2-{test_name}-teams-{suffix}"));
    let default_provider = engine.id();
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider,
                default_model: default_model.to_string(),
                reasoning: reasoning.map(str::to_string),
                team_data_dir: Some(team_root.clone()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let parent = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some(parent_title.to_string()),
            workspace: std::env::current_dir().unwrap().display().to_string(),
            workspace_id: Some("workspace-test".to_string()),
            root_id: Some("root-test".to_string()),
            provider: Some(parent_provider.to_string()),
            model: Some("gpt-5.6-sol".to_string()),
            selection_mode: Some(ModelSelectionMode::manual(
                parent_provider,
                "gpt-5.6-sol",
                Some(REASONING_ULTRA.to_string()),
            )),
            tool_allowlist,
            service_tier: None,
            developer_instructions: Some("parent developer contract".to_string()),
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap();
    (runtime, parent.thread_id, thread_root, team_root)
}

async fn codex_v2_team_runtime(test_name: &str) -> (Arc<Runtime>, ThreadId, PathBuf, PathBuf) {
    build_codex_v2_runtime(
        test_name,
        Arc::new(FakeInferenceEngine),
        "mock",
        None,
        "Codex V2 parent",
        roder_api::catalog::PROVIDER_CODEX,
        vec!["read".to_string()],
    )
    .await
}

async fn codex_v2_pending_runtime(
    test_name: &str,
) -> (
    Arc<Runtime>,
    ThreadId,
    PathBuf,
    PathBuf,
    tokio::sync::mpsc::UnboundedReceiver<ThreadId>,
) {
    let (started_tx, started_rx) = tokio::sync::mpsc::unbounded_channel();
    let (runtime, parent_id, thread_root, team_root) = build_codex_v2_runtime(
        test_name,
        Arc::new(PendingCodexV2Engine {
            started: started_tx,
        }),
        "gpt-5.6-sol",
        Some(REASONING_ULTRA),
        "Codex V2 pending parent",
        PROVIDER_CODEX,
        Vec::new(),
    )
    .await;
    (runtime, parent_id, thread_root, team_root, started_rx)
}

async fn start_pending_parent_turn(
    runtime: &Arc<Runtime>,
    parent_thread_id: &ThreadId,
    authority: Option<(&str, &str)>,
) -> TurnId {
    runtime
        .start_turn(StartTurnRequest {
            thread_id: parent_thread_id.clone(),
            message: "root work".to_string(),
            images: Vec::new(),
            provider_override: Some(PROVIDER_CODEX.to_string()),
            model_override: Some("gpt-5.6-sol".to_string()),
            reasoning_override: Some(REASONING_ULTRA.to_string()),
            workspace: std::env::current_dir().unwrap().display().to_string(),
            instructions: InstructionBundle {
                system: Some("test system".to_string()),
                developer: authority.map(|(developer, _)| developer.to_string()),
                developer_context: None,
            },
            developer_context: authority.map(|(_, context)| context.to_string()),
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap()
}

fn control_call(id: &str, name: &str) -> ToolCallCompleted {
    ToolCallCompleted {
        id: id.to_string(),
        name: name.to_string(),
        arguments: "{}".to_string(),
    }
}

async fn wait_for_inference_start(
    started: &mut tokio::sync::mpsc::UnboundedReceiver<ThreadId>,
    expected_thread_id: &ThreadId,
) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if started.recv().await.as_ref() == Some(expected_thread_id) {
                break;
            }
        }
    })
    .await
    .expect("turn must reach pending inference");
}

async fn interrupt_team_turns(runtime: &Arc<Runtime>, team: &TeamState) {
    for member in team.members.iter().rev() {
        if let Some(turn_id) = member.current_turn_id.clone() {
            runtime
                .interrupt_turn(member.thread_id.clone(), turn_id)
                .await
                .unwrap();
        }
    }
}

async fn register_test_active_turn(runtime: &Arc<Runtime>, thread_id: &ThreadId, turn_id: &str) {
    let (abort, _registration) = AbortHandle::new_pair();
    runtime.active_turns.write().await.insert(
        turn_id.to_string(),
        ActiveTurnHandle {
            thread_id: thread_id.clone(),
            abort,
            steers: Arc::new(Mutex::new(Vec::new())),
            steer_changed: tokio::sync::watch::channel(0).0,
            drain: Arc::new(TurnDrainHandle {
                thread_id: thread_id.clone(),
                interrupt_requested: AtomicBool::new(false),
                interrupt_reason: Mutex::new(None),
                completed: AtomicBool::new(false),
                completed_notify: Notify::new(),
            }),
        },
    );
}

#[tokio::test]
async fn runtime_drain_marks_stuck_turn_as_timed_out() {
    let (runtime, thread_id, thread_root, team_root) = codex_v2_team_runtime("drain-timeout").await;
    let turn_id = "drain-timeout-turn".to_string();
    register_test_active_turn(&runtime, &thread_id, &turn_id).await;

    let outcome = runtime
        .drain_active_turns(std::time::Duration::from_millis(1))
        .await;
    assert_eq!(
        outcome,
        RuntimeDrainOutcome::DeadlineExceeded {
            interrupted_turn_ids: vec![turn_id.clone()],
            remaining_turn_ids: vec![turn_id.clone()],
        }
    );

    let lifecycle = runtime.turn_lifecycle_snapshot(&thread_id).await.unwrap();
    assert!(lifecycle.records.iter().any(|record| {
        record.turn_id == turn_id
            && record.state == TurnLifecycleState::InterruptRequested
            && record.cleanup == TurnCleanupState::TimedOut
            && record.reason == Some(TurnLifecycleReason::Shutdown)
    }));
    let metrics = runtime.lifecycle_metrics();
    assert_eq!(metrics.shutdown_drain_count, 1);
    assert_eq!(metrics.deadline_exceeded_count, 1);
    assert_eq!(metrics.clean_shutdown_count, 0);
    assert_eq!(metrics.persistence_failed_count, 0);
    assert!(
        metrics.shutdown_drain_duration_ms_total >= 1,
        "deadline fixture must contribute a bounded drain duration"
    );

    runtime.turn_drains.write().await.remove(&turn_id);
    runtime.resume_accepting_turns();
    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}
