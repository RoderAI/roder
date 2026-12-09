use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::default_true;
use crate::overlay::{ConfigOverlay, parse_bool};
use crate::overlay_fields;
use crate::tools::TuiConfig;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReliabilityConfig {
    pub max_consecutive_tool_failures: Option<u32>,
    pub max_tool_failures_per_turn: Option<u32>,
    pub max_model_calls_per_turn: Option<u32>,
    /// Whether hitting `max_consecutive_tool_failures` continues the turn
    /// (with one factual notice per failure streak) instead of stopping it.
    /// Unset: interactive and eval turns continue, non-interactive turns stop.
    /// `false` stops interactive turns too.
    pub continue_on_failure_limit: Option<bool>,
    /// Number of times a non-interactive/eval turn may be nudged to keep working
    /// after the model returns a final message with no tool calls. Defaults to 0
    /// (disabled); the eval runtime profile defaults it to 1.
    pub empty_tool_call_nudges: Option<u32>,
    pub provider_retry_max_attempts: Option<u32>,
    pub provider_retry_initial_backoff_ms: Option<u64>,
    pub provider_retry_backoff_factor: Option<u32>,
    #[serde(default)]
    pub provider_retry_status_codes: Vec<u16>,
    pub retry_empty_provider_body: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpeedPolicyConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub orientation_reasoning: Option<String>,
    pub execution_reasoning: Option<String>,
    pub verification_reasoning: Option<String>,
    pub recovery_reasoning: Option<String>,
    pub eval_deadline_seconds: Option<u64>,
}

impl Default for SpeedPolicyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            orientation_reasoning: None,
            execution_reasoning: None,
            verification_reasoning: None,
            recovery_reasoning: None,
            eval_deadline_seconds: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextConfig {
    #[serde(default = "default_true")]
    pub file_backed_dynamic_context: bool,
    /// Append a one-line descriptive usage meter (round, context fill, thread
    /// tokens, turn time) to the last tool result of each tool round. The
    /// meter lives only in the in-memory turn transcript and is never persisted.
    #[serde(default)]
    pub meter: bool,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            file_backed_dynamic_context: true,
            meter: false,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubagentsConfig {
    #[serde(default)]
    pub enabled: bool,
    pub default_agent: Option<String>,
    pub default_timeout_seconds: Option<u64>,
    pub max_concurrent: Option<usize>,
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub include_child_transcript: bool,
    #[serde(default)]
    pub expose_per_type: bool,
    #[serde(default)]
    pub allow_extension_overrides: bool,
    #[serde(default)]
    pub live_test: bool,
    #[serde(default)]
    pub disk: SubagentsDiskConfig,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubagentsDiskConfig {
    pub user_dir: Option<PathBuf>,
    pub workspace_dir: Option<PathBuf>,
}

/// Env override for the swarm subagent count cap.
pub const RODER_AGENT_SWARM_MAX_SUBAGENTS_ENV: &str = "RODER_AGENT_SWARM_MAX_SUBAGENTS";
/// Env override for the swarm normal-phase concurrency cap.
pub const RODER_AGENT_SWARM_MAX_CONCURRENCY_ENV: &str = "RODER_AGENT_SWARM_MAX_CONCURRENCY";
/// Env override for the swarm initial-launch burst limit.
pub const RODER_AGENT_SWARM_INITIAL_LAUNCH_LIMIT_ENV: &str =
    "RODER_AGENT_SWARM_INITIAL_LAUNCH_LIMIT";
/// Env override for the swarm pacing interval in milliseconds.
pub const RODER_AGENT_SWARM_LAUNCH_INTERVAL_MS_ENV: &str = "RODER_AGENT_SWARM_LAUNCH_INTERVAL_MS";
/// Env override for the swarm per-child timeout in seconds.
pub const RODER_AGENT_SWARM_CHILD_TIMEOUT_SECONDS_ENV: &str =
    "RODER_AGENT_SWARM_CHILD_TIMEOUT_SECONDS";
/// Env override for the number of rate-limit retries per swarm child.
pub const RODER_AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_ENV: &str =
    "RODER_AGENT_SWARM_RATE_LIMIT_MAX_RETRIES";
/// Env override for the swarm rate-limit base backoff in milliseconds.
pub const RODER_AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS_ENV: &str =
    "RODER_AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS";
/// Env override for the minimum interval between global rate-limit capacity
/// shrinks, in milliseconds.
pub const RODER_AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS_ENV: &str =
    "RODER_AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS";
/// Env override for the quiet window after which global rate-limit capacity
/// recovers by one, in milliseconds.
pub const RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS_ENV: &str =
    "RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS";

/// `[agent_swarm]` config block (roadmap phase 104). All fields are optional;
/// unset fields fall back to the bounded defaults in
/// [`roder_api::subagents::AgentSwarmConfig`].
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSwarmConfig {
    pub max_subagents: Option<usize>,
    pub initial_launch_limit: Option<usize>,
    pub launch_interval_ms: Option<u64>,
    pub max_concurrency: Option<usize>,
    pub child_timeout_seconds: Option<u64>,
    pub rate_limit_max_retries: Option<usize>,
    pub rate_limit_base_backoff_ms: Option<u64>,
    pub rate_limit_shrink_interval_ms: Option<u64>,
    pub rate_limit_recovery_interval_ms: Option<u64>,
}

impl ConfigOverlay<AgentSwarmConfig> for roder_api::subagents::AgentSwarmConfig {
    fn apply_overlay(&mut self, overlay: &AgentSwarmConfig) {
        overlay_fields!(self, overlay, {
            copy max_subagents,
            copy initial_launch_limit,
            copy launch_interval_ms,
            opt max_concurrency,
            opt child_timeout_seconds,
            copy rate_limit_max_retries,
            copy rate_limit_base_backoff_ms,
            copy rate_limit_shrink_interval_ms,
            copy rate_limit_recovery_interval_ms,
        });
    }
}

impl ConfigOverlay for AgentSwarmConfig {
    fn apply_overlay(&mut self, overlay: &Self) {
        overlay_fields!(self, overlay, {
            opt max_subagents,
            opt initial_launch_limit,
            opt launch_interval_ms,
            opt max_concurrency,
            opt child_timeout_seconds,
            opt rate_limit_max_retries,
            opt rate_limit_base_backoff_ms,
            opt rate_limit_shrink_interval_ms,
            opt rate_limit_recovery_interval_ms,
        });
    }
}

/// Resolve the effective swarm scheduler config: bounded defaults, overlaid by
/// `[agent_swarm]`, overlaid by `RODER_AGENT_SWARM_*` env, then clamped so no
/// source can request unbounded fanout.
pub fn resolve_agent_swarm_config(
    config: Option<&AgentSwarmConfig>,
) -> roder_api::subagents::AgentSwarmConfig {
    resolve_agent_swarm_config_with(config, |key| std::env::var(key).ok())
}

/// Testable variant of [`resolve_agent_swarm_config`] with an injected env
/// lookup.
pub fn resolve_agent_swarm_config_with(
    config: Option<&AgentSwarmConfig>,
    env: impl Fn(&str) -> Option<String>,
) -> roder_api::subagents::AgentSwarmConfig {
    let parse = |key| env(key).and_then(|v| v.trim().parse().ok());
    let parse_u64 = |key| env(key).and_then(|v| v.trim().parse().ok());
    let env_overlay = AgentSwarmConfig {
        max_subagents: parse(RODER_AGENT_SWARM_MAX_SUBAGENTS_ENV),
        initial_launch_limit: parse(RODER_AGENT_SWARM_INITIAL_LAUNCH_LIMIT_ENV),
        launch_interval_ms: parse_u64(RODER_AGENT_SWARM_LAUNCH_INTERVAL_MS_ENV),
        max_concurrency: parse(RODER_AGENT_SWARM_MAX_CONCURRENCY_ENV),
        child_timeout_seconds: parse_u64(RODER_AGENT_SWARM_CHILD_TIMEOUT_SECONDS_ENV),
        rate_limit_max_retries: parse(RODER_AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_ENV),
        rate_limit_base_backoff_ms: parse_u64(RODER_AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS_ENV),
        rate_limit_shrink_interval_ms: parse_u64(
            RODER_AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS_ENV,
        ),
        rate_limit_recovery_interval_ms: parse_u64(
            RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS_ENV,
        ),
    };

    let mut resolved = roder_api::subagents::AgentSwarmConfig::default();
    if let Some(config) = config {
        resolved.apply_overlay(config);
    }
    resolved.apply_overlay(&env_overlay);
    resolved.clamped()
}

/// `[lifecycle]` policy shared by TUI, CLI, and app-server shutdown paths.
/// All fields are optional so existing configurations retain bounded defaults.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LifecycleConfig {
    /// Total bounded shutdown-drain budget in milliseconds.
    pub shutdown_drain_timeout_ms: Option<u64>,
    /// Time a local process may handle a cooperative stop before forced kill.
    pub process_grace_timeout_ms: Option<u64>,
    /// Time reserved to observe the forced-kill/reap path before task abort.
    pub process_kill_timeout_ms: Option<u64>,
    /// Whether thread/session terminal events cancel associated background tasks.
    pub cancel_tasks_on_session_end: Option<bool>,
    /// Number of completed process diagnostics retained in the in-memory process
    /// registry. Durable lifecycle records are intentionally not pruned here.
    pub max_completed_process_diagnostics: Option<usize>,
}

impl ConfigOverlay for LifecycleConfig {
    fn apply_overlay(&mut self, overlay: &Self) {
        overlay_fields!(self, overlay, {
            opt shutdown_drain_timeout_ms,
            opt process_grace_timeout_ms,
            opt process_kill_timeout_ms,
            opt cancel_tasks_on_session_end,
            opt max_completed_process_diagnostics,
        });
    }
}

/// Canonical environment override for `[lifecycle].shutdown_drain_timeout_ms`.
pub const RODER_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS_ENV: &str =
    "RODER_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS";
/// Canonical environment override for `[lifecycle].process_grace_timeout_ms`.
pub const RODER_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS_ENV: &str =
    "RODER_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS";
/// Canonical environment override for `[lifecycle].process_kill_timeout_ms`.
pub const RODER_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS_ENV: &str =
    "RODER_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS";
/// Canonical environment override for `[lifecycle].cancel_tasks_on_session_end`.
pub const RODER_LIFECYCLE_CANCEL_TASKS_ON_SESSION_END_ENV: &str =
    "RODER_LIFECYCLE_CANCEL_TASKS_ON_SESSION_END";
/// Canonical environment override for
/// `[lifecycle].max_completed_process_diagnostics`.
pub const RODER_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS_ENV: &str =
    "RODER_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS";

pub const DEFAULT_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS: u64 = 5_000;
pub const DEFAULT_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS: u64 = 250;
pub const DEFAULT_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS: u64 = 1_000;
pub const DEFAULT_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS: usize = 64;
pub const MAX_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS: u64 = 45_000;
pub const MAX_LIFECYCLE_PROCESS_TIMEOUT_MS: u64 = 10_000;
pub const MAX_LIFECYCLE_COMPLETED_PROCESS_DIAGNOSTICS: usize = 1_024;

/// Effective, bounded lifecycle policy. This contains only public timing and
/// boolean policy, never process identifiers or provider details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedLifecycleConfig {
    pub shutdown_drain_timeout_ms: u64,
    pub process_grace_timeout_ms: u64,
    pub process_kill_timeout_ms: u64,
    pub cancel_tasks_on_session_end: bool,
    pub max_completed_process_diagnostics: usize,
}

impl Default for ResolvedLifecycleConfig {
    fn default() -> Self {
        Self {
            shutdown_drain_timeout_ms: DEFAULT_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS,
            process_grace_timeout_ms: DEFAULT_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS,
            process_kill_timeout_ms: DEFAULT_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS,
            cancel_tasks_on_session_end: true,
            max_completed_process_diagnostics: DEFAULT_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS,
        }
    }
}

/// Resolve lifecycle policy with canonical environment variables taking
/// precedence over `[lifecycle]`. The legacy TUI setting and environment
/// variable remain shutdown-timeout fallbacks only when the canonical setting
/// is absent.
pub fn resolve_lifecycle_config(
    config: Option<&LifecycleConfig>,
    legacy_tui: Option<&TuiConfig>,
) -> ResolvedLifecycleConfig {
    resolve_lifecycle_config_with(config, legacy_tui, |key| std::env::var(key).ok())
}

/// Testable [`resolve_lifecycle_config`] variant with an injected environment.
pub fn resolve_lifecycle_config_with(
    config: Option<&LifecycleConfig>,
    legacy_tui: Option<&TuiConfig>,
    env: impl Fn(&str) -> Option<String>,
) -> ResolvedLifecycleConfig {
    let legacy_shutdown = env("RODER_SHUTDOWN_DRAIN_TIMEOUT_MS")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or_else(|| legacy_tui.and_then(|tui| tui.shutdown_drain_timeout_ms));

    let mut effective = LifecycleConfig {
        shutdown_drain_timeout_ms: legacy_shutdown,
        ..LifecycleConfig::default()
    };
    if let Some(config) = config {
        effective.apply_overlay(config);
    }
    let env_overlay = LifecycleConfig {
        shutdown_drain_timeout_ms: env(RODER_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS_ENV)
            .and_then(|value| value.trim().parse::<u64>().ok()),
        process_grace_timeout_ms: env(RODER_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS_ENV)
            .and_then(|value| value.trim().parse::<u64>().ok()),
        process_kill_timeout_ms: env(RODER_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS_ENV)
            .and_then(|value| value.trim().parse::<u64>().ok()),
        cancel_tasks_on_session_end: env(RODER_LIFECYCLE_CANCEL_TASKS_ON_SESSION_END_ENV)
            .and_then(|value| parse_bool(&value)),
        max_completed_process_diagnostics: env(
            RODER_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS_ENV,
        )
        .and_then(|value| value.trim().parse::<usize>().ok()),
    };
    effective.apply_overlay(&env_overlay);

    let shutdown_drain_timeout_ms = effective
        .shutdown_drain_timeout_ms
        .unwrap_or(DEFAULT_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS)
        .clamp(1, MAX_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS);
    let process_grace_timeout_ms = effective
        .process_grace_timeout_ms
        .unwrap_or(DEFAULT_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS)
        .clamp(1, MAX_LIFECYCLE_PROCESS_TIMEOUT_MS)
        .min(shutdown_drain_timeout_ms);
    let process_kill_timeout_ms = effective
        .process_kill_timeout_ms
        .unwrap_or(DEFAULT_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS)
        .clamp(1, MAX_LIFECYCLE_PROCESS_TIMEOUT_MS)
        .min(shutdown_drain_timeout_ms);
    let cancel_tasks_on_session_end = effective.cancel_tasks_on_session_end.unwrap_or(true);
    let max_completed_process_diagnostics = effective
        .max_completed_process_diagnostics
        .unwrap_or(DEFAULT_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS)
        .min(MAX_LIFECYCLE_COMPLETED_PROCESS_DIAGNOSTICS);

    ResolvedLifecycleConfig {
        shutdown_drain_timeout_ms,
        process_grace_timeout_ms,
        process_kill_timeout_ms,
        cancel_tasks_on_session_end,
        max_completed_process_diagnostics,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentTeamsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub display_mode: roder_api::teams::AgentTeamDisplayMode,
    pub default_teammate_model: Option<String>,
    #[serde(default)]
    pub require_plan_approval: bool,
    pub max_teammates: Option<usize>,
    #[serde(default)]
    pub split_panes: AgentTeamsSplitPaneConfig,
}

impl Default for AgentTeamsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            display_mode: roder_api::teams::AgentTeamDisplayMode::Auto,
            default_teammate_model: Some("lead".to_string()),
            require_plan_approval: false,
            max_teammates: Some(5),
            split_panes: AgentTeamsSplitPaneConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentTeamsSplitPaneConfig {
    #[serde(default = "default_true")]
    pub reuse_existing_tmux_session: bool,
    pub tmux_command: Option<String>,
    pub iterm2_command: Option<String>,
}

impl Default for AgentTeamsSplitPaneConfig {
    fn default() -> Self {
        Self {
            reuse_existing_tmux_session: true,
            tmux_command: Some("tmux".to_string()),
            iterm2_command: Some("it2".to_string()),
        }
    }
}
