pub(crate) mod sampling;
pub(crate) mod turn_compaction;

mod cleanup;
mod codex_v2;
mod compaction_flow;
mod compaction_template;
mod config;
#[cfg(feature = "durable")]
mod durable;
mod eager_tools;
mod events_cache;
mod execution_receipts;
mod idle_compaction;
mod instructions;
mod model_fallback;
mod model_fallback_rules;
mod model_policy;
mod owner_handoff;
mod patch_progress;
mod pending;
mod reliability_guard;
mod runner_lifecycle;
mod runner_sessions;
mod sampling_output;
mod service_tier;
mod stream_accumulator;
mod team_lifecycle;
mod team_mailbox;
mod thread_actions;
mod thread_admission;
mod thread_history;
mod thread_policy;
mod thread_title;
mod thread_unload;
mod threads;
mod todo_continuation;
mod tool_advertisement;
mod tool_approvals;
mod tool_round;
mod turn_completion;
mod turn_control;
mod turn_driver;
mod turn_followup;
mod turn_start;
mod types;
mod usage_accounting;

#[cfg(test)]
mod codex_v2_lifecycle_tests;
#[cfg(test)]
mod codex_v2_tests;
#[cfg(test)]
mod item_identity_tests;
#[cfg(test)]
mod mailbox_test_helpers;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use anyhow::Context;
use futures::StreamExt;
use futures::future::{AbortHandle, Abortable, BoxFuture};
use roder_api::ModelRef;
use roder_api::browser_routing::apply_browser_routing;
use roder_api::catalog::{
    EDIT_TOOL_EDIT, EDIT_TOOL_PATCH, PROVIDER_GEMINI, REASONING_NONE, REASONING_ULTRA,
    built_in_model_profile, lookup_model_ref, lookup_provider_model,
    model_supports_reasoning_effort,
};
use roder_api::context::PolicyGate;
use roder_api::events::*;
use roder_api::extension::ExtensionRegistry;
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchConfig, HostedWebSearchMode, InferenceEngine,
    InferenceEvent, InferenceTurnContext, InstructionBundle, ModelHarnessProfile,
    ModelSchemaPolicy, ModelSelection, OutputConfig, ProviderTurnCleanup, ReasoningConfig,
    RuntimeHints, RuntimeProfile, TokenUsage, ToolCallCompleted, ToolSearchConfig,
    ToolSearchConfigOverlay, finish_reason_from_stop_reason,
};
use roder_api::inference_routing::{InferenceRoutingOutcome, ModelSelectionMode};
use roder_api::lifecycle::{
    LifecycleMetricsSnapshot, TurnCleanupOwnership, TurnCleanupState, TurnLifecycleReason,
    TurnLifecycleRecord, TurnLifecycleSnapshot, TurnLifecycleState, turn_lifecycle_snapshot,
};
use roder_api::policy_mode::{PolicyDecision, PolicyMode};
use roder_api::reliability::{
    ReliabilityContext, ReliabilityDetails, ReliabilityErrorClass, ReliabilityLimitDecision,
    ReliabilityLimitRecorded, ReliabilityRequestPolicy, ReliabilityRetryDecision,
    ReliabilityRetryRecorded, provider_retry_delay_ms,
};
use roder_api::remote_runner::{
    RemoteRunnerProvider, RemoteRunnerSession, RemoteWorkspace, RunnerDestination,
    RunnerSessionState, ThreadRunnerBinding,
};
use roder_api::subagents::SubagentDefinition;
use roder_api::teams::{
    TeamId, TeamMailboxMessage, TeamMailboxMessageKind, TeamMemberDescriptor, TeamMemberRole,
    TeamMemberStatus,
};
use roder_api::thread::{
    ThreadItemEvent, ThreadItemEventKind, ThreadMetadata, ThreadSnapshot, ThreadStore,
    ThreadUsageMetadata, is_synthetic_event_thread_id, validate_thread_workspace,
};
use roder_api::tools::{ToolCall, ToolChoice, ToolExecutionContext, ToolRegistry, ToolResult};
use roder_api::transcript::{
    AssistantMessage, ErrorRecord, InputImage, ReasoningSummary, ToolCallRecord, ToolResultRecord,
    TranscriptItem, UserMessage,
};
use roder_sandbox::ScopedFilesystem;
use roder_sandbox::process::LocalProcessRunner;
use roder_skills::{SkillRegistry, SkillRegistryOptions};
use time::{Duration, OffsetDateTime};
use tokio::sync::{Mutex, Notify, RwLock, oneshot};

use crate::artifacts::{
    ContextArtifactStore as FilesystemContextArtifactStore, default_context_artifact_dir,
};
use crate::bus::EventBus;
use crate::fake_provider::FakeInferenceEngine;
use crate::goals::RuntimeGoalController;
use crate::inference_routing::{
    InferenceRoutingRequest, RuntimeInferenceRouterConfig, collect_inference_routing_candidates,
    route_inference_selection, transcript_failure_count_since,
};
use crate::instructions::{
    apply_agent_swarm_mode, apply_codex_multi_agent_mode, apply_model_instruction_overlay,
    apply_parallel_web_tools, apply_runtime_profile, apply_task_ledger_required,
    apply_thread_developer_instructions, apply_turn_developer_context,
};
use crate::policy_gate::DefaultPolicyGate;
use crate::reliability::{
    ReliabilityLimitHit, RuntimeReliabilityConfig, TurnReliabilityState,
    provider_stream_retry_cause,
};
pub use crate::speed_policy::RuntimeSpeedPolicyConfig;
use crate::speed_policy::{SpeedPolicyState, reasoning_from_decision};
use crate::subagent_traces::{RuntimeAgentSwarmProgressSink, RuntimeSubagentTraceSink};
use crate::teams::{TeamManager, TeamMemberStartRequest, TeamStartRequest, TeamState};
use crate::thread_item_cache::{ThreadItemCache, ThreadItemCacheEntry};
use crate::tool_result_images::ToolImages;
use crate::verification_gate::VerificationGateState;
use crate::workflows::RuntimeDynamicWorkflowConfig;

use eager_tools::EagerTools;
use events_cache::{should_persist_thread_event, turn_item_event};
use model_policy::*;
use patch_progress::PatchProgressTracker;
use reliability_guard::*;
use runner_sessions::{RunnerSessionSlot, RunnerSessionSlotState, RunnerToolExecutionLockRegistry};
use sampling::{
    SamplingPreempted, SamplingRetry, completed_call_replayed, preemptible, wait_for_steer,
};
use sampling_output::{OutputContext, SamplingOutput};
use team_lifecycle::canonical_team_member_path;
use team_mailbox::format_mailbox_messages;
#[cfg(test)]
use tool_round::{agent_swarm_child_count, parse_swarm_counts};

pub use model_policy::validate_edit_tool;
pub(crate) use model_policy::{
    allowlist_permits, custom_chat_prompt_limit, tool_search_for_provider_model,
};
pub(crate) use reliability_guard::deadline_remaining_seconds;
use types::{
    ActiveTurnHandle, InferenceTimeoutAction, InheritedTurnContext, MailboxDeliveryAck,
    QueuedTurnSteer, TurnDrainHandle,
};
pub use types::{
    CreateThreadRequest, CustomChatProviderBudget, DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS,
    ExternalToolResolution, RuntimeConfig, RuntimeDrainOutcome, StartTurnRequest, ThreadActivity,
    ThreadRunnerSelection,
};
pub(crate) use types::{
    PendingExternalToolCall, PendingToolApproval, PendingUserInput, ThreadTurnOverrides,
    TurnRunOutcome,
};

/// Injected when `continue_on_failure_limit` turns a consecutive-tool-failure
/// limit into a continuation, or as the empty-tool-call persistence nudge, so
/// the model keeps working instead of ending the turn early.
const RELIABILITY_CONTINUATION_PROMPT: &str = "Verify the task is fully complete. If any part remains unfinished or unverified, keep working using the available tools — try an alternative approach if one is failing. Only stop once the solution is complete and verified; if it is already complete, restate your final answer.";
/// Capacity of the runtime event broadcast ring buffer. Sized for generous
/// headroom across streaming bursts and brief TUI render stalls.
const EVENT_BUS_CAPACITY: usize = 16_384;

/// Turn id reported to session-scoped local hooks (`SessionStart` / `SessionEnd`).
const SESSION_HOOK_TURN_ID: &str = "session";
pub(crate) const FINAL_ANSWER_PHASE: &str = "final_answer";
pub(crate) const TASK_LEDGER_TOOL_NAME: &str = "task_ledger.update";
const TASK_LEDGER_COMPLETION_REMINDER_LIMIT: u8 = 2;
const TASK_LEDGER_SCOREABLE_CHECKPOINT_SECONDS: u64 = 180;
const TASK_LEDGER_SCOREABLE_CHECKPOINT_LIMIT: u8 = 1;
pub(crate) const MIN_CHILD_DEADLINE_SECONDS: u64 = 2;
const MODEL_PROFILE_TRACE_KIND: &str = "model_profile_segment";
const MODEL_SWITCH_SUMMARY_PREFIX: &str = "Model switch summary:";
const PROVIDER_CLEANUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

pub struct Runtime {
    pub bus: EventBus,
    pub registry: ExtensionRegistry,
    pub(crate) config: RwLock<RuntimeConfig>,
    pub(crate) execution_lease: Option<Arc<crate::execution_lease::RuntimeExecutionLease>>,
    pub(crate) pending_tool_approvals: Mutex<HashMap<String, PendingToolApproval>>,
    pub(crate) pending_user_inputs: Mutex<HashMap<String, PendingUserInput>>,
    pub(crate) pending_external_tool_calls: Mutex<HashMap<String, PendingExternalToolCall>>,
    /// Serializes turn admission with shutdown quiescing.
    turn_admission: Mutex<()>,
    active_turns: RwLock<HashMap<TurnId, ActiveTurnHandle>>,
    turn_drains: RwLock<HashMap<TurnId, Arc<TurnDrainHandle>>>,
    turn_usage: Mutex<HashMap<TurnId, Arc<Mutex<usage_accounting::TurnUsageAccounting>>>>,
    thread_usage_metadata_lock: Mutex<()>,
    provider_turn_cleanups: std::sync::Mutex<HashMap<TurnId, Arc<dyn ProviderTurnCleanup>>>,
    accepting_turns: AtomicBool,
    lifecycle_persistence_failures: AtomicUsize,
    lifecycle_shutdown_drains: AtomicUsize,
    lifecycle_clean_shutdowns: AtomicUsize,
    lifecycle_deadline_exceeded: AtomicUsize,
    lifecycle_persistence_failed_drains: AtomicUsize,
    lifecycle_restart_reconciliations: AtomicUsize,
    lifecycle_shutdown_drain_duration_ms_total: AtomicUsize,
    provider_cleanup_confirmed: AtomicUsize,
    provider_cleanup_timed_out: AtomicUsize,
    provider_cleanup_unknown: AtomicUsize,
    active_turns_changed: Notify,
    active_turn_selections: RwLock<HashMap<TurnId, ModelSelectionMode>>,
    idle_compactions: Mutex<HashMap<ThreadId, oneshot::Sender<()>>>,
    compaction_templates: RwLock<HashMap<ThreadId, AgentInferenceRequest>>,
    thread_admission_gates: Mutex<HashMap<ThreadId, Arc<Mutex<()>>>>,
    session_hook_started: RwLock<HashSet<ThreadId>>,
    active_turn_contexts: RwLock<HashMap<TurnId, InheritedTurnContext>>,
    allow_local_workspaces: AtomicBool,
    team_member_turn_contexts: Mutex<HashMap<ThreadId, InheritedTurnContext>>,
    workspace: PathBuf,
    pub(crate) teams: TeamManager,
    pub(crate) agent_team_spawn_lock: Mutex<()>,
    pub(crate) roadmaps: Mutex<roder_roadmap::RoadmapRuntime>,
    pub(crate) reviews: Mutex<Vec<crate::review::ReviewRecord>>,
    pub workflows: roder_dynamic_workflows::WorkflowManager,
    pub(crate) goals: Arc<RuntimeGoalController>,
    context_artifacts: roder_api::artifacts::ContextArtifactStore,
    pub(crate) thread_store: Option<Arc<dyn ThreadStore>>,
    thread_item_cache: Mutex<ThreadItemCache>,
    pub(crate) tool_registry: ToolRegistry,
    pub(crate) thread_events: crate::thread_events::ThreadEvents,
    media_generation: Arc<crate::media_generation::MediaGenerationService>,
    pub(crate) skills: RwLock<SkillRegistry>,
    event_sink_dispatcher: tokio::sync::OnceCell<crate::event_sink_dispatch::EventSinkDispatcher>,
    pub(crate) compaction_hysteresis:
        std::sync::Mutex<HashMap<ThreadId, crate::compaction_runtime::CompactionState>>,
    agent_swarm_modes: RwLock<HashMap<ThreadId, bool>>,
    ultra_modes: RwLock<HashMap<ThreadId, bool>>,
    thread_policy_modes: RwLock<HashMap<ThreadId, PolicyMode>>,
    /// Open side chats, which thread lists leave out.
    pub(crate) side_threads: RwLock<HashSet<ThreadId>>,
    runner_sessions: Arc<Mutex<HashMap<ThreadId, Arc<RunnerSessionSlot>>>>,
    runner_tool_execution_locks: RunnerToolExecutionLockRegistry,
    pub(crate) tool_scheduler: Arc<roder_api::tools::ToolExecutionBarrier>,
}

impl Runtime {
    pub fn new(registry: ExtensionRegistry, config: RuntimeConfig) -> anyhow::Result<Self> {
        anyhow::ensure!(
            config.model_context_window != Some(0),
            "model_context_window must be positive"
        );
        if registry.inference_engines.is_empty() {
            anyhow::bail!("at least one inference engine must be registered");
        }
        validate_runtime_config_reasoning(&config)?;
        validate_runtime_inference_router_config(&registry, &config)?;

        let bus = EventBus::new(EVENT_BUS_CAPACITY);
        let thread_store = registry
            .thread_stores
            .first()
            .map(|factory| factory.create());
        let mut tool_registry = ToolRegistry::default();
        for contributor in &registry.tools {
            contributor
                .contribute(&mut tool_registry)
                .with_context(|| format!("tool contributor {} failed", contributor.id()))?;
        }
        crate::agent_control_tools::contribute_agent_control_tools(&mut tool_registry)?;
        crate::thread_events::contribute_tools(&mut tool_registry)?;
        if config.dynamic_workflows.enabled {
            crate::workflows::contribute_tools(&mut tool_registry)?;
        }
        let workflows = config.dynamic_workflows.manager();

        let media_generation = Arc::new(crate::media_generation::MediaGenerationService::new(
            registry.media_generator_providers.clone(),
            config.media_generation.clone(),
        ));
        tool_registry.replace(Arc::new(
            crate::media_generation::MediaGenerateImageTool::new(media_generation.clone()),
        ));

        let team_data_dir = config.team_data_dir.clone();
        let workspace = config
            .workspace
            .clone()
            .map(PathBuf::from)
            .unwrap_or(std::env::current_dir()?);
        let roadmap_data_dir = config
            .roadmap_data_dir
            .clone()
            .unwrap_or_else(|| workspace.join(".roder"));
        let context_artifacts = thread_store
            .as_ref()
            .and_then(|store| store.context_artifact_store())
            .or_else(|| {
                thread_store
                    .as_ref()
                    .and_then(|store| store.local_thread_root())
                    .map(FilesystemContextArtifactStore::shared_thread_scoped)
            })
            .unwrap_or_else(|| {
                FilesystemContextArtifactStore::shared_legacy(default_context_artifact_dir())
            });
        let goals = Arc::new(RuntimeGoalController::new(
            bus.clone(),
            thread_store.clone(),
        ));
        let runtime = Self {
            bus,
            registry,
            config: RwLock::new(config),
            execution_lease: None,
            pending_tool_approvals: Mutex::new(HashMap::new()),
            pending_user_inputs: Mutex::new(HashMap::new()),
            pending_external_tool_calls: Mutex::new(HashMap::new()),
            turn_admission: Mutex::new(()),
            active_turns: RwLock::new(HashMap::new()),
            turn_drains: RwLock::new(HashMap::new()),
            turn_usage: Mutex::new(HashMap::new()),
            thread_usage_metadata_lock: Mutex::new(()),
            provider_turn_cleanups: std::sync::Mutex::new(HashMap::new()),
            accepting_turns: AtomicBool::new(true),
            lifecycle_persistence_failures: AtomicUsize::new(0),
            lifecycle_shutdown_drains: AtomicUsize::new(0),
            lifecycle_clean_shutdowns: AtomicUsize::new(0),
            lifecycle_deadline_exceeded: AtomicUsize::new(0),
            lifecycle_persistence_failed_drains: AtomicUsize::new(0),
            lifecycle_restart_reconciliations: AtomicUsize::new(0),
            lifecycle_shutdown_drain_duration_ms_total: AtomicUsize::new(0),
            provider_cleanup_confirmed: AtomicUsize::new(0),
            provider_cleanup_timed_out: AtomicUsize::new(0),
            provider_cleanup_unknown: AtomicUsize::new(0),
            active_turns_changed: Notify::new(),
            active_turn_selections: RwLock::new(HashMap::new()),
            idle_compactions: Mutex::default(),
            compaction_templates: RwLock::new(HashMap::new()),
            thread_admission_gates: Mutex::new(HashMap::new()),
            session_hook_started: RwLock::new(HashSet::new()),
            active_turn_contexts: RwLock::new(HashMap::new()),
            allow_local_workspaces: AtomicBool::new(true),
            team_member_turn_contexts: Mutex::new(HashMap::new()),
            workspace: workspace.clone(),
            teams: TeamManager::new(
                team_data_dir.unwrap_or_else(crate::teams::default_team_data_dir),
            ),
            agent_team_spawn_lock: Mutex::new(()),
            roadmaps: Mutex::new(roder_roadmap::RoadmapRuntime::new(
                workspace,
                roadmap_data_dir,
            )),
            reviews: Mutex::new(Vec::new()),
            workflows,
            goals,
            context_artifacts,
            thread_store,
            thread_item_cache: Mutex::new(ThreadItemCache::default()),
            tool_registry,
            thread_events: crate::thread_events::ThreadEvents::default(),
            media_generation,
            skills: RwLock::new(SkillRegistry::load(SkillRegistryOptions::new(
                PathBuf::new(),
            ))),
            event_sink_dispatcher: tokio::sync::OnceCell::new(),
            compaction_hysteresis: crate::compaction_runtime::compaction_hysteresis_state(),
            agent_swarm_modes: RwLock::new(HashMap::new()),
            ultra_modes: RwLock::new(HashMap::new()),
            thread_policy_modes: RwLock::new(HashMap::new()),
            side_threads: RwLock::new(HashSet::new()),
            runner_sessions: Arc::new(Mutex::new(HashMap::new())),
            runner_tool_execution_locks: Mutex::new(HashMap::new()),
            tool_scheduler: Arc::new(roder_api::tools::ToolExecutionBarrier::default()),
        };
        runtime.bus.emit(RoderEvent::RuntimeStarted(RuntimeStarted {
            timestamp: OffsetDateTime::now_utc(),
        }));
        for manifest in &runtime.registry.manifests {
            runtime
                .bus
                .emit(RoderEvent::ExtensionRegistered(ExtensionRegistered {
                    extension_id: manifest.id.clone(),
                    timestamp: OffsetDateTime::now_utc(),
                }));
        }
        Ok(runtime)
    }

    pub fn from_engine(engine: Arc<dyn InferenceEngine>) -> anyhow::Result<Self> {
        let mut builder = roder_api::extension::ExtensionRegistryBuilder::new();
        builder.inference_engine(engine);
        Self::new(builder.build()?, RuntimeConfig::default())
    }

    pub fn fake() -> anyhow::Result<Self> {
        Self::from_engine(Arc::new(FakeInferenceEngine))
    }
}
