use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InferenceTimeoutAction {
    ScoreableCheckpoint,
    Finalization,
}

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub default_provider: String,
    pub default_model: String,
    pub reasoning: Option<String>,
    pub auto_compact_token_limit: Option<u32>,
    pub model_context_window: Option<u32>,
    /// Explicit per-model compaction limits, before catalog profiles are merged.
    pub model_auto_compact_token_limits: HashMap<ModelRef, u32>,
    /// Provider-scoped limits for custom Chat Completions engines.
    pub custom_chat_providers: HashMap<String, CustomChatProviderBudget>,
    /// Configured `context_window` of each custom provider, whatever its wire
    /// protocol. Compaction budgets and the turn meter read it through
    /// [`crate::effective_context_window`].
    pub custom_provider_context_windows: HashMap<String, u32>,
    pub file_backed_dynamic_context: bool,
    /// `[context] meter`: append a descriptive per-round usage line to the
    /// last tool result of each tool round, in the turn's in-memory transcript only.
    pub turn_meter: bool,
    pub hosted_web_search: HostedWebSearchConfig,
    pub tool_search: ToolSearchConfig,
    pub provider_tool_search: HashMap<String, ToolSearchConfigOverlay>,
    pub model_tool_search: HashMap<ModelRef, ToolSearchConfigOverlay>,
    pub model_edit_tools: HashMap<ModelRef, String>,
    pub model_parallel_tool_calls: HashMap<ModelRef, bool>,
    pub model_profiles: HashMap<ModelRef, ModelHarnessProfile>,
    pub tool_allowlist: Vec<String>,
    /// Seconds a host-executed external tool call may stay unresolved before it fails with a timeout error.
    pub external_tool_timeout_seconds: u64,
    pub command_shell: String,
    pub workspace: Option<String>,
    pub policy_mode: PolicyMode,
    /// Whether agent-swarm mode is active (roadmap 104). When on, the runtime
    /// injects the swarm reminder into each turn's developer instructions so any
    /// client benefits, not just the TUI.
    pub agent_swarm_mode: bool,
    /// Whether ultra mode is active. When on, the runtime injects proactive
    /// multi-agent delegation policy for any model (not only Codex Sol/Terra
    /// Ultra effort). Selecting Ultra reasoning on Sol/Terra still enables
    /// proactive multi-agent for that model without requiring this flag.
    pub ultra_mode: bool,
    pub runtime_profile: RuntimeProfile,
    pub inference_router: RuntimeInferenceRouterConfig,
    pub speed_policy: RuntimeSpeedPolicyConfig,
    pub dynamic_workflows: RuntimeDynamicWorkflowConfig,
    pub reliability: RuntimeReliabilityConfig,
    /// Positive wall-clock limit for a turn in any runtime profile. `None` or zero is unbounded.
    pub turn_deadline_seconds: Option<u64>,
    pub remote_runner_destination: Option<RunnerDestination>,
    pub team_data_dir: Option<PathBuf>,
    pub roadmap_data_dir: Option<PathBuf>,
    pub media_generation: crate::media_generation::RuntimeMediaGenerationConfig,
    /// `[review]` settings: the review sub-turn and its publishers.
    pub review: crate::review::RuntimeReviewConfig,
}

#[derive(Debug, Clone, Default)]
pub struct CustomChatProviderBudget {
    pub context_window: Option<u32>,
    pub tool_allowlist: Vec<String>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            reasoning: None,
            auto_compact_token_limit: None,
            model_context_window: None,
            model_auto_compact_token_limits: HashMap::new(),
            custom_chat_providers: HashMap::new(),
            custom_provider_context_windows: HashMap::new(),
            file_backed_dynamic_context: true,
            turn_meter: false,
            hosted_web_search: HostedWebSearchConfig::cached(),
            tool_search: ToolSearchConfig::default(),
            provider_tool_search: HashMap::new(),
            model_tool_search: HashMap::new(),
            model_edit_tools: HashMap::new(),
            model_parallel_tool_calls: HashMap::new(),
            model_profiles: HashMap::new(),
            tool_allowlist: Vec::new(),
            external_tool_timeout_seconds: DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS,
            command_shell: roder_api::command_shell::default_command_shell(),
            workspace: None,
            policy_mode: PolicyMode::Default,
            agent_swarm_mode: false,
            ultra_mode: false,
            runtime_profile: RuntimeProfile::Interactive,
            inference_router: RuntimeInferenceRouterConfig::default(),
            speed_policy: RuntimeSpeedPolicyConfig::default(),
            dynamic_workflows: RuntimeDynamicWorkflowConfig::default(),
            reliability: RuntimeReliabilityConfig::default(),
            turn_deadline_seconds: None,
            remote_runner_destination: None,
            team_data_dir: None,
            roadmap_data_dir: None,
            media_generation: crate::media_generation::RuntimeMediaGenerationConfig::default(),
            review: crate::review::RuntimeReviewConfig::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartTurnRequest {
    pub thread_id: ThreadId,
    pub message: String,
    pub images: Vec<InputImage>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
    pub workspace: String,
    pub instructions: InstructionBundle,
    /**
     * Per-turn developer-authority context for this turn's InstructionBundle.
     * Applies to every inference round of the turn, is never written to
     * thread state. Automatic goal continuations retain it; later explicit
     * turns receive only the context supplied by their host.
     */
    pub developer_context: Option<String>,
    pub task_ledger_required: bool,
    /**
     * Per-turn provider service tier (OpenAI `service_tier`, e.g.
     * `"priority"` for Fast mode). Carried to every inference round of the
     * turn as `RuntimeHints::service_tier`; `None` inherits the thread and provider
     * default. Providers without a tier concept ignore it.
     */
    pub service_tier_override: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateThreadRequest {
    /// Default provider service tier for this thread.
    pub service_tier: Option<String>,
    pub title: Option<String>,
    pub workspace: String,
    pub workspace_id: Option<String>,
    pub root_id: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub selection_mode: Option<ModelSelectionMode>,
    /// Per-thread tool filter applied on top of the runtime allowlist. Empty = no filtering.
    pub tool_allowlist: Vec<String>,
    /// Host-supplied instructions added to the developer slot of every turn's inference request.
    pub developer_instructions: Option<String>,
    /// Host-executed tool specs advertised to the model on every turn of this thread.
    pub external_tools: Vec<roder_api::tools::ToolSpec>,
    /// Explicit remote-runner binding for the thread's native coding tools.
    pub runner: Option<ThreadRunnerSelection>,
}

/**
 * Thread-level remote-runner selection. The destination config is persisted
 * with the thread, so secrets must reach the provider through its
 * environment, not this config.
 */
#[derive(Debug, Clone)]
pub struct ThreadRunnerSelection {
    pub provider_id: String,
    pub config: serde_json::Value,
    /// Absolute path on the runner used as the thread's coding-tool workspace root.
    pub workspace: String,
    /**
     * Extra absolute runner paths file reads may resolve under, beyond
     * `workspace`. Writes and the working directory stay confined to
     * `workspace`.
     */
    pub read_roots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPlanExit {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub request_id: String,
    pub target_mode: PolicyMode,
    pub plan_summary: Option<String>,
    pub next_steps: Vec<String>,
    pub requested_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
}

pub(crate) struct PendingToolApproval {
    pub(crate) thread_id: ThreadId,
    pub(crate) turn_id: TurnId,
    pub(crate) tool_id: String,
    pub(crate) tool_name: String,
    pub(crate) call: roder_api::tools::ToolCall,
    pub(crate) context: Option<ToolExecutionContext>,
    pub(crate) tx: oneshot::Sender<bool>,
}

pub(crate) struct PendingUserInput {
    pub(crate) thread_id: ThreadId,
    pub(crate) turn_id: TurnId,
    pub(crate) tx: oneshot::Sender<serde_json::Value>,
}

/// Host answer to an external tool call delivered via `tools/resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalToolResolution {
    pub output: String,
    pub is_error: bool,
}

pub(crate) struct PendingExternalToolCall {
    pub(crate) thread_id: ThreadId,
    pub(crate) turn_id: TurnId,
    pub(crate) tool_id: String,
    pub(crate) tool_name: String,
    pub(crate) tx: oneshot::Sender<ExternalToolResolution>,
}

#[derive(Clone)]
pub(super) struct ActiveTurnHandle {
    pub(super) thread_id: ThreadId,
    pub(super) abort: AbortHandle,
    pub(super) steers: Arc<Mutex<Vec<QueuedTurnSteer>>>,
    pub(super) steer_changed: tokio::sync::watch::Sender<u64>,
    pub(super) drain: Arc<TurnDrainHandle>,
}

/// Tracks a task after it has been interrupted and removed from the interactive
/// active-turn map. This lets users start a follow-up turn immediately while a
/// bounded runtime shutdown can still await the original task's cleanup.
pub(super) struct TurnDrainHandle {
    pub(super) thread_id: ThreadId,
    pub(super) interrupt_requested: AtomicBool,
    pub(super) interrupt_reason: Mutex<Option<TurnLifecycleReason>>,
    pub(super) completed: AtomicBool,
    pub(super) completed_notify: Notify,
}

/// Result of a bounded runtime drain. `Clean` proves the runtime's own turn
/// tasks have reached their cleanup paths; provider-specific child-process
/// reaping remains an explicit provider capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeDrainOutcome {
    Clean {
        interrupted_turn_ids: Vec<TurnId>,
    },
    DeadlineExceeded {
        interrupted_turn_ids: Vec<TurnId>,
        remaining_turn_ids: Vec<TurnId>,
    },
    /// At least one lifecycle transition initiated by this drain could not be
    /// durably appended. The runtime still made its best cleanup attempt, but
    /// callers must not claim a persisted terminal state as proof of recovery.
    PersistenceFailed {
        interrupted_turn_ids: Vec<TurnId>,
        remaining_turn_ids: Vec<TurnId>,
    },
}

#[derive(Clone)]
pub(super) struct QueuedTurnSteer {
    pub(super) message: UserMessage,
    pub(super) mailbox_ack: Option<MailboxDeliveryAck>,
}

#[derive(Clone)]
pub(super) struct MailboxDeliveryAck {
    pub(super) team_id: TeamId,
    pub(super) message_ids: Vec<String>,
}

#[derive(Clone)]
pub(super) struct InheritedTurnContext {
    pub(super) workspace: String,
    pub(super) instructions: InstructionBundle,
    pub(super) developer_context: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadActivity {
    pub active_turn_id: Option<TurnId>,
    pub active_flags: Vec<String>,
}

/// Per-thread settings persisted at thread creation and applied to every turn.
#[derive(Debug, Clone, Default)]
pub(crate) struct ThreadTurnOverrides {
    pub(crate) tool_allowlist: Vec<String>,
    pub(crate) developer_instructions: Option<String>,
    pub(crate) external_tools: Vec<roder_api::tools::ToolSpec>,
    pub(crate) service_tier: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnRunOutcome {
    Completed,
    Stopped,
}

impl PendingPlanExit {
    pub fn new(
        thread_id: ThreadId,
        turn_id: TurnId,
        request_id: String,
        target_mode: PolicyMode,
        plan_summary: Option<String>,
        next_steps: Vec<String>,
    ) -> Self {
        let requested_at = OffsetDateTime::now_utc();
        Self {
            thread_id,
            turn_id,
            request_id,
            target_mode,
            plan_summary,
            next_steps,
            requested_at,
            expires_at: Some(requested_at + default_plan_exit_timeout()),
        }
    }

    pub fn is_expired(&self, now: OffsetDateTime) -> bool {
        self.expires_at.is_some_and(|expires_at| now >= expires_at)
    }
}

pub fn default_plan_exit_timeout() -> Duration {
    Duration::minutes(10)
}

pub const DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS: u64 = 300;

pub(super) struct TurnState {
    pub(super) req: StartTurnRequest,
    pub(super) turn_id: TurnId,
    pub(super) cfg: RuntimeConfig,
    pub(super) runtime_profile: RuntimeProfile,
    pub(super) turn_deadline: Option<OffsetDateTime>,
    pub(super) deadline_finalization_reserve: u64,
    pub(super) default_provider: String,
    pub(super) default_model: String,
    pub(super) turn_inference_router: RuntimeInferenceRouterConfig,
    pub(super) turn_inference_router_profile: Option<String>,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) model_profile: Option<ModelHarnessProfile>,
    pub(super) transcript: Vec<TranscriptItem>,
    /// This turn's prompt as it entered the transcript; compaction keeps it
    /// verbatim.
    pub(super) turn_prompt: Option<TranscriptItem>,
    /// The stable context head this turn's window starts with; local
    /// compaction keeps it in place.
    pub(super) stable_head: Vec<TranscriptItem>,
    pub(super) compacted_this_turn: bool,
    pub(super) agent_swarm_mode_active: bool,
    pub(super) ultra_mode_active: bool,
    pub(super) thread_overrides: ThreadTurnOverrides,
    pub(super) final_assistant_text: String,
    pub(super) final_provider_metadata: Option<serde_json::Value>,
    pub(super) verification_gate: VerificationGateState,
    pub(super) speed_policy: SpeedPolicyState,
    pub(super) reliability: TurnReliabilityState,
    pub(super) turn_finish_reason: Option<String>,
    pub(super) deadline_finalization_requested: bool,
    pub(super) deadline_scoreable_completion_requested: bool,
    pub(super) task_ledger_completion_reminders: u8,
    pub(super) task_ledger_scoreable_checkpoints: u8,
    pub(super) todo_continuation: super::todo_continuation::TodoContinuation,
    pub(super) empty_tool_call_nudges_used: u32,
    pub(super) provider_stream_retry_attempts: u32,
    pub(super) context_limit_recovery_attempts: u32,
    pub(super) routing_candidates:
        Option<Vec<roder_api::inference_routing::InferenceRoutingCandidate>>,
    pub(super) routing_transcript_start: usize,
    pub(super) routing_escalations: u32,
    pub(super) model_switch_summary_selection: Option<ModelSelection>,
    pub(super) excluded_models: Vec<ModelSelection>,
    pub(super) excluded_providers: Vec<String>,
    pub(super) excluded_provider_families: Vec<String>,
    pub(super) forced_round_selection: Option<(ModelSelection, Option<ReasoningConfig>)>,
    pub(super) model_fallback_attempts: u32,
    /// Present only when `RuntimeConfig::turn_meter` is enabled.
    pub(super) meter: Option<super::turn_meter::TurnMeterState>,
}

impl TurnState {
    pub(super) fn inference_timeout(&self) -> Option<(OffsetDateTime, InferenceTimeoutAction)> {
        inference_timeout_deadline(
            self.turn_deadline,
            self.runtime_profile,
            self.req.task_ledger_required,
            self.deadline_finalization_reserve,
            self.deadline_finalization_requested || self.deadline_scoreable_completion_requested,
            self.task_ledger_scoreable_checkpoints,
            &self.transcript,
        )
    }
}
