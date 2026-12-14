use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::TokenUsage;
use roder_api::lifecycle::TurnLifecycleRecord;
use roder_api::policy_mode::PolicyMode;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::external_tools::ToolExecutorLease;
use crate::items::Item;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: TurnId,
    pub items: Vec<Item>,
    pub items_view: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    /**
     * Normalized stop reason of the turn's terminal inference step ("stop",
     * "length", "toolUse", "contentFilter", "refusal", or a provider-native
     * value passed through). Present on `turn/completed` for completed turns.
     */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInputItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: Option<String>,
    pub path: Option<String>,
    #[serde(default, alias = "image_url", skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStartParams {
    /// Default provider service tier for this turn only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    pub thread_id: ThreadId,
    #[serde(default)]
    pub input: Vec<TurnInputItem>,
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /**
     * Per-turn developer-authority context layered after the thread's
     * developerInstructions for this turn only. Never persisted to thread
     * metadata; absent means no per-turn context.
     */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub developer_context: Option<String>,
    /// The client can render A2UI 1.0 replies. Only selects host-defined guidance.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_a2ui: bool,
    /**
     * Per-turn MCP bearer token forwarded to MCP servers for this thread's
     * subsequent tool calls. Refreshes the volatile thread credential without
     * changing persisted thread metadata.
     */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_auth_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_mode: Option<PolicyMode>,
    #[serde(default)]
    pub task_ledger_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStartResult {
    pub turn_id: TurnId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerParams {
    pub thread_id: ThreadId,
    pub expected_turn_id: TurnId,
    #[serde(default)]
    pub input: Vec<TurnInputItem>,
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerResult {
    pub turn_id: TurnId,
}

/// Queue input after a delegated agent finishes its current work.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnFollowUpParams {
    pub thread_id: ThreadId,
    pub expected_turn_id: TurnId,
    #[serde(default)]
    pub input: Vec<TurnInputItem>,
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnFollowUpResult {
    pub turn_id: TurnId,
    pub disposition: roder_api::backend::QueuedInputDisposition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInterruptParams {
    pub thread_id: ThreadId,
    pub turn_id: Option<TurnId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInterruptResult {
    pub turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_queue: Option<roder_api::backend::BackendQueuedText>,
}

/// Additive notification payload emitted whenever the runtime persists a
/// lifecycle transition. It contains classifications and stable IDs only; no
/// provider command line, process handle, or credential material is exposed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnLifecycleUpdatedNotification {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub lifecycle: TurnLifecycleRecord,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadStateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadStateResult {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_approvals: Vec<roder_api::events::ApprovalRequested>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_user_inputs: Vec<roder_api::events::UserInputRequested>,
    pub mode: PolicyMode,
    pub pending_plan_exit: Option<PendingPlanExitDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPlanExitDescriptor {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub request_id: String,
    pub target_mode: PolicyMode,
    pub plan_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub next_steps: Vec<String>,
    pub requested_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetServiceTierParams {
    pub thread_id: ThreadId,
    /// None clears the thread default. Per-turn overrides still take precedence.
    pub service_tier: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetServiceTierResult {
    pub thread_id: ThreadId,
    pub service_tier: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetModeParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub mode: PolicyMode,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetModeResult {
    pub mode: PolicyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetAgentSwarmModeParams {
    pub enabled: bool,
    /// How swarm mode was entered: `manual` (persistent toggle), `task`
    /// (one-shot prompt), or `tool` (implicit `agent_swarm` entry).
    #[serde(default = "default_agent_swarm_trigger")]
    pub trigger: roder_api::subagents::AgentSwarmModeTrigger,
    /// Thread to scope swarm mode to. When set, the toggle is stored as a
    /// per-thread override so it does not leak into other threads sharing the
    /// runtime. When omitted, the runtime-global default is toggled (legacy
    /// behavior).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

fn default_agent_swarm_trigger() -> roder_api::subagents::AgentSwarmModeTrigger {
    roder_api::subagents::AgentSwarmModeTrigger::Manual
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetAgentSwarmModeResult {
    pub enabled: bool,
    /// Echoes the thread the toggle was scoped to, when it was per-thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetUltraModeParams {
    pub enabled: bool,
    /// How ultra mode was entered: `manual` (persistent toggle) or `task`
    /// (one-shot prompt).
    #[serde(default = "default_ultra_mode_trigger")]
    pub trigger: roder_api::subagents::UltraModeTrigger,
    /// Thread to scope ultra mode to. When set, the toggle is stored as a
    /// per-thread override so it does not leak into other threads sharing the
    /// runtime. When omitted, the runtime-global default is toggled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

fn default_ultra_mode_trigger() -> roder_api::subagents::UltraModeTrigger {
    roder_api::subagents::UltraModeTrigger::Manual
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetUltraModeResult {
    pub enabled: bool,
    /// Echoes the thread the toggle was scoped to, when it was per-thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadExitPlanParams {
    pub request_id: String,
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadExitPlanResult {
    pub resolved: bool,
    pub mode: PolicyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadResolveApprovalParams {
    pub approval_id: String,
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadResolveApprovalResult {
    pub resolved: bool,
}

/// Completes a pending host-executed tool call published via `thread/toolExecutionRequested`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsResolveParams {
    pub request_id: String,
    pub output: String,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<ToolExecutorLease>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsResolveResult {
    pub resolved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadResolveUserInputParams {
    pub request_id: String,
    pub answers: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadResolveUserInputResult {
    pub resolved: bool,
}
