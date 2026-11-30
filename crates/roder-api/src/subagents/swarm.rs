use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::events::{ThreadId, TurnId};

/// Canonical model-facing swarm tool name. Single source of truth shared by
/// the tool registration (`roder-ext-subagents`) and the core turn loop's
/// exclusivity enforcement (`roder-core`).
pub const AGENT_SWARM_TOOL_NAME: &str = "agent_swarm";

/// Literal placeholder replaced with each `agent_swarm` item value.
pub const AGENT_SWARM_PROMPT_PLACEHOLDER: &str = "{{item}}";

/// Default upper bound on swarm child count. Config may lower but not exceed it.
pub const AGENT_SWARM_MAX_SUBAGENTS: usize = 128;
/// Default number of children that may start immediately before pacing applies.
pub const AGENT_SWARM_INITIAL_LAUNCH_LIMIT: usize = 5;
/// Default pacing interval between additional child launches, in milliseconds.
pub const AGENT_SWARM_LAUNCH_INTERVAL_MS: u64 = 700;
/// Default number of times a child is retried after a provider rate limit
/// before it is reported as failed.
pub const AGENT_SWARM_RATE_LIMIT_MAX_RETRIES: usize = 4;
/// Default base backoff between rate-limit retries, in milliseconds (doubled
/// each subsequent attempt: 3s, 6s, 12s, ...).
pub const AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS: u64 = 3_000;
/// Hard cap on rate-limit retries so config/env can never make a swarm wait
/// unboundedly.
pub const AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_CAP: usize = 8;
/// Default minimum interval between successive global rate-limit capacity
/// shrinks, in milliseconds. While the provider keeps rate-limiting, the swarm
/// shrinks its global capacity by one at most this often, so it throttles
/// smoothly instead of collapsing on the first burst of 429s.
pub const AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS: u64 = 2_000;
/// Default quiet window after which the swarm recovers one unit of global
/// rate-limit capacity, in milliseconds (3 minutes). Any fresh rate limit
/// restarts the window, and recovery happens at most once per quiet window.
pub const AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS: u64 = 180_000;

fn default_rate_limit_max_retries() -> usize {
    AGENT_SWARM_RATE_LIMIT_MAX_RETRIES
}

fn default_rate_limit_base_backoff_ms() -> u64 {
    AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS
}

fn default_rate_limit_shrink_interval_ms() -> u64 {
    AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS
}

fn default_rate_limit_recovery_interval_ms() -> u64 {
    AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS
}

/// Canonical swarm-mode reminder injected into a turn's developer instructions
/// (server-side) while agent-swarm mode is active, so the model reaches for the
/// `agent_swarm` fanout tool. Shared by the runtime injection and the TUI label
/// so the wording stays in one place.
pub const AGENT_SWARM_MODE_REMINDER: &str = "Agent-swarm mode is active. The user requests proactive delegation for this task. \
Identify independent work early. When parallelism will materially help, dispatch bounded assignments \
with spawn_agent before doing that work yourself. Give each worker an outcome, non-overlapping scope, \
and verification criteria. Keep the critical path moving locally; share discoveries that change another \
worker's task via send_message, and reuse an idle worker via followup_task. Wait only when blocked \
on results. Inspect the evidence, resolve conflicting findings, and verify the integrated result before \
reporting completion. Do simple or tightly coupled work directly; do not spawn just to fill slots. \
When the task splits into \
several similarly-shaped subtasks over different inputs, call the agent_swarm tool exactly once \
with a prompt_template containing {{item}} and an items array (or resume_agent_ids), and make it \
the only tool call in that response. agent_swarm dispatches configured roles only: its \
subagent_type must exactly match a role advertised in the tool schema, and lane names such as \
scout are not role IDs. Do not rely on a lane to add missing tools; for generic repository work \
use spawn_agent when available.";

/// Canonical ultra-mode reminder for one-shot `/ultra <prompt>` turns. Persistent
/// ultra mode injects proactive multi-agent policy server-side instead of
/// prepending this to the user-visible transcript.
pub const ULTRA_MODE_REMINDER: &str = "Ultra mode is active for this task. Prefer proactive, \
bounded multi-agent delegation via spawn_agent (and agent_swarm when many similar items apply) \
whenever parallel work would materially improve speed or quality. Keep the lead focused on \
orchestration, synthesis, and decisions the workers cannot make alone.";

/// Emitted when agent-swarm mode is toggled on a runtime/thread.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmModeChanged {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub enabled: bool,
    pub trigger: AgentSwarmModeTrigger,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: time::OffsetDateTime,
}

/// Emitted when ultra mode is toggled on a runtime/thread. Ultra mode enables
/// proactive multi-agent delegation for any model (not only Codex Sol/Terra
/// Ultra effort).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UltraModeChanged {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub enabled: bool,
    pub trigger: UltraModeTrigger,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: time::OffsetDateTime,
}

/// Emitted when the `agent_swarm` tool begins fanning out children, so any
/// app-server/SDK/TUI client can observe the swarm as a whole. Per-child
/// progress flows through the existing `Subagent*` trace events.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmStarted {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub tool_id: String,
    /// Children the swarm will launch (item-based spawns plus resumes).
    pub child_count: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: time::OffsetDateTime,
}

/// Emitted when the `agent_swarm` tool finishes, carrying the aggregate child
/// outcome counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmCompleted {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub tool_id: String,
    pub completed: usize,
    pub failed: usize,
    pub aborted: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: time::OffsetDateTime,
}

/// A running tally of swarm children as they resolve, used for live progress.
/// `resolved` is `completed + failed + aborted`; clients can render
/// `resolved/total` as a progress bar without tracking individual children.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmProgressSnapshot {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub aborted: usize,
}

impl AgentSwarmProgressSnapshot {
    /// Children that have finished (in any outcome).
    pub fn resolved(&self) -> usize {
        self.completed + self.failed + self.aborted
    }
}

/// Emitted each time a swarm child resolves, so a client can render a live
/// "N/total done" progress tick between `AgentSwarmStarted` and
/// `AgentSwarmCompleted` rather than only the final result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmProgress {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub tool_id: String,
    pub snapshot: AgentSwarmProgressSnapshot,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: time::OffsetDateTime,
}

/// Sink the runtime supplies on a tool-execution context so the `agent_swarm`
/// tool can publish live progress snapshots (carrying the runtime's thread/turn
/// ids and the bus emitter) without the tool depending on `roder-core`.
#[async_trait::async_trait]
pub trait AgentSwarmProgressSink: Send + Sync {
    async fn emit_progress(
        &self,
        thread_id: &str,
        turn_id: &str,
        tool_id: &str,
        snapshot: AgentSwarmProgressSnapshot,
    );
}

/// Why a batch of tool calls violates the `agent_swarm` exclusivity rule:
/// `agent_swarm` must be the only tool call in a single model response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSwarmBatchViolation {
    /// More than one `agent_swarm` call appeared in the same response.
    MultipleSwarms {
        /// Whether non-swarm tool calls were also present in the batch.
        has_other_tools: bool,
    },
    /// Exactly one `agent_swarm` call was mixed with other tool calls.
    MixedWithOtherTools,
}

impl AgentSwarmBatchViolation {
    /// Actionable retry text returned to the model for every call in the
    /// denied batch, so it re-issues `agent_swarm` by itself.
    pub fn deny_message(self) -> String {
        match self {
            Self::MultipleSwarms { has_other_tools } => {
                let mut message = String::from(
                    "agent_swarm must be called one swarm at a time. Multiple agent_swarm calls \
                     are not forbidden, but issue them sequentially: call one agent_swarm, wait \
                     for its result, then call the next; or merge the work into a single \
                     agent_swarm when one swarm can cover it.",
                );
                if has_other_tools {
                    message.push_str(
                        " agent_swarm also must not be combined with other tools in the same \
                         response.",
                    );
                }
                message
            }
            Self::MixedWithOtherTools => String::from(
                "agent_swarm must be the only tool call in a model response. Retry with a single \
                 agent_swarm call by itself, then call any other tools after it returns.",
            ),
        }
    }
}

/// Detect whether a batch of tool-call names violates the `agent_swarm`
/// exclusivity rule. Returns `None` when the batch is valid: no `agent_swarm`
/// call, or exactly one `agent_swarm` call by itself.
pub fn agent_swarm_batch_violation<'a>(
    tool_names: impl Iterator<Item = &'a str>,
) -> Option<AgentSwarmBatchViolation> {
    let mut total = 0usize;
    let mut swarm = 0usize;
    for name in tool_names {
        total += 1;
        if name == AGENT_SWARM_TOOL_NAME {
            swarm += 1;
        }
    }
    if swarm == 0 || (swarm == 1 && total == 1) {
        return None;
    }
    if swarm > 1 {
        Some(AgentSwarmBatchViolation::MultipleSwarms {
            has_other_tools: total > swarm,
        })
    } else {
        Some(AgentSwarmBatchViolation::MixedWithOtherTools)
    }
}

/// How a swarm-mode session was entered.
///
/// `manual` is a persistent toggle (`/agent-swarm on`); `task` is a one-shot
/// `/agent-swarm <prompt>`; `tool` is implicit entry from the `agent_swarm`
/// tool call. Only `manual` stays active across turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSwarmModeTrigger {
    Manual,
    Task,
    Tool,
}

impl AgentSwarmModeTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Task => "task",
            Self::Tool => "tool",
        }
    }

    /// One-shot triggers auto-exit at the end of the relevant turn.
    pub fn should_auto_exit(self) -> bool {
        matches!(self, Self::Task | Self::Tool)
    }
}

/// How ultra mode was entered. `manual` is a persistent `/ultra on` toggle;
/// `task` is a one-shot `/ultra <prompt>`. Only `manual` stays active across
/// turns. Selecting Codex Sol/Terra Ultra reasoning still enables proactive
/// multi-agent for that model without flipping this mode flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UltraModeTrigger {
    Manual,
    Task,
}

impl UltraModeTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Task => "task",
        }
    }

    /// One-shot triggers auto-exit at the end of the relevant turn.
    pub fn should_auto_exit(self) -> bool {
        matches!(self, Self::Task)
    }
}

/// Whether a swarm child is a fresh spawn or a resume of an existing agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSwarmChildKind {
    Spawn,
    Resume,
}

impl AgentSwarmChildKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Spawn => "spawn",
            Self::Resume => "resume",
        }
    }
}

/// Final outcome of a single swarm child.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSwarmChildOutcome {
    Completed,
    Failed,
    Aborted,
}

impl AgentSwarmChildOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }
}

/// Whether an aborted child had started running before cancellation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSwarmChildState {
    Started,
    NotStarted,
}

impl AgentSwarmChildState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::NotStarted => "not_started",
        }
    }
}

/// Parsed `agent_swarm` tool input, before any child is dispatched.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentSwarmRequest {
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_template: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// Map of existing subagent agent_id to the prompt used to resume it.
    /// Resumed children are dispatched before new item-based spawns.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resume_agent_ids: BTreeMap<String, String>,
}

/// One ordered child to dispatch as part of a swarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSwarmChildSpec {
    /// 1-based ordering index, stable across the whole swarm.
    pub index: usize,
    pub kind: AgentSwarmChildKind,
    /// The item value (for spawns) used to render the prompt, when present.
    pub item: Option<String>,
    /// The fully-rendered prompt for this child.
    pub prompt: String,
    /// For resumes, the existing agent id to continue.
    pub resume_agent_id: Option<String>,
}

/// Tunable scheduler/bounds for swarm fanout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSwarmConfig {
    /// Hard upper bound on children per swarm. Never exceeds
    /// [`AGENT_SWARM_MAX_SUBAGENTS`].
    pub max_subagents: usize,
    /// Children allowed to start immediately before pacing applies.
    pub initial_launch_limit: usize,
    /// Pacing interval between additional launches, in milliseconds.
    pub launch_interval_ms: u64,
    /// Optional cap on simultaneously-active children (normal phase).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<usize>,
    /// Optional per-child timeout override, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_timeout_seconds: Option<u64>,
    /// Times a child is retried after a provider rate limit before failing.
    #[serde(default = "default_rate_limit_max_retries")]
    pub rate_limit_max_retries: usize,
    /// Base backoff between rate-limit retries, in milliseconds (doubled each
    /// subsequent attempt).
    #[serde(default = "default_rate_limit_base_backoff_ms")]
    pub rate_limit_base_backoff_ms: u64,
    /// Minimum interval between successive global rate-limit capacity shrinks,
    /// in milliseconds. Sustained rate limits shrink global capacity by one at
    /// most this often.
    #[serde(default = "default_rate_limit_shrink_interval_ms")]
    pub rate_limit_shrink_interval_ms: u64,
    /// Quiet window with no rate limit after which the swarm recovers one unit
    /// of global rate-limit capacity, in milliseconds. A fresh rate limit
    /// restarts the window.
    #[serde(default = "default_rate_limit_recovery_interval_ms")]
    pub rate_limit_recovery_interval_ms: u64,
}

impl Default for AgentSwarmConfig {
    fn default() -> Self {
        Self {
            max_subagents: AGENT_SWARM_MAX_SUBAGENTS,
            initial_launch_limit: AGENT_SWARM_INITIAL_LAUNCH_LIMIT,
            launch_interval_ms: AGENT_SWARM_LAUNCH_INTERVAL_MS,
            max_concurrency: None,
            child_timeout_seconds: None,
            rate_limit_max_retries: AGENT_SWARM_RATE_LIMIT_MAX_RETRIES,
            rate_limit_base_backoff_ms: AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS,
            rate_limit_shrink_interval_ms: AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS,
            rate_limit_recovery_interval_ms: AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS,
        }
    }
}

impl AgentSwarmConfig {
    /// Clamp config into a bounded, deterministic range so config (or env) can
    /// never request unbounded fanout, a zero-sized ramp, or an unbounded
    /// rate-limit wait.
    pub fn clamped(mut self) -> Self {
        self.max_subagents = self.max_subagents.clamp(1, AGENT_SWARM_MAX_SUBAGENTS);
        self.initial_launch_limit = self.initial_launch_limit.max(1);
        if let Some(cap) = self.max_concurrency {
            self.max_concurrency = Some(cap.max(1));
        }
        if let Some(timeout) = self.child_timeout_seconds {
            self.child_timeout_seconds = Some(timeout.max(1));
        }
        self.rate_limit_max_retries = self
            .rate_limit_max_retries
            .min(AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_CAP);
        self
    }
}
