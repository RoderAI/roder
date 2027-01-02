use std::path::{Path, PathBuf};

use roder_api::inference::RuntimeProfile;
use roder_api::notifications::NotificationKind;
use roder_api::policy_mode::PolicyMode;
use roder_core::inference_routing::RuntimeInferenceRouterConfig;
use roder_core::model_profiles::{
    ModelHarnessProfileOverride, ModelProfileOverrides, ModelProfileReasoningOverride,
};
use roder_core::{
    RuntimeDynamicWorkflowConfig, RuntimeReliabilityConfig, RuntimeSpeedPolicyConfig,
    validate_edit_tool,
};
use roder_ext_subagents::{AgentLoadConfig, load_agent_definitions};
use roder_extension_host::{DefaultNotificationsConfig, DefaultSubagentsConfig};

use crate::args::{CliOptions, parse_policy_mode, parse_runtime_profile};
use crate::bootstrap::trim_nonempty;

pub(crate) fn resolve_review_config(
    cfg: Option<&roder_config::ReviewConfig>,
) -> roder_core::review::RuntimeReviewConfig {
    roder_core::review::RuntimeReviewConfig {
        default_publisher: cfg.and_then(|cfg| cfg.default_publisher.clone()),
        model: cfg.and_then(|cfg| cfg.model.clone()),
    }
}

pub(crate) fn resolve_media_generation_config(
    media: Option<&roder_config::MediaConfig>,
) -> roder_core::media_generation::RuntimeMediaGenerationConfig {
    let mut resolved = roder_core::media_generation::RuntimeMediaGenerationConfig::default();
    let Some(media) = media else {
        return resolved;
    };
    resolved.artifacts_dir = media.artifacts_dir.clone();
    resolved.max_read_bytes = media.max_read_bytes;
    if let Some(image_generation) = media.image_generation.as_ref() {
        resolved.default_provider = image_generation.default_provider.clone();
        resolved.default_model = image_generation.default_model.clone();
        if let Some(max_outputs) = image_generation.max_outputs {
            resolved.max_outputs = max_outputs;
        }
        if let Some(max_input_images) = image_generation.max_input_images {
            resolved.max_input_images = max_input_images;
        }
    }
    resolved
}

pub(crate) fn resolve_notifications_config(
    config: Option<&roder_config::NotificationsConfig>,
) -> anyhow::Result<DefaultNotificationsConfig> {
    let Some(config) = config else {
        return Ok(DefaultNotificationsConfig::default());
    };
    let enabled_kinds = if config.kinds.is_empty() {
        DefaultNotificationsConfig::default().enabled_kinds
    } else {
        config
            .kinds
            .iter()
            .map(|kind| parse_notification_kind(kind))
            .collect::<anyhow::Result<Vec<_>>>()?
    };
    Ok(DefaultNotificationsConfig {
        enabled: config.enabled,
        terminal: config.terminal.enabled,
        desktop: config.desktop.enabled,
        enabled_kinds,
    })
}

fn parse_notification_kind(kind: &str) -> anyhow::Result<NotificationKind> {
    match kind.trim().replace('-', "_").to_ascii_lowercase().as_str() {
        "needs_input" => Ok(NotificationKind::NeedsInput),
        "turn_idle" => Ok(NotificationKind::TurnIdle),
        "task_completed" => Ok(NotificationKind::TaskCompleted),
        "task_failed" => Ok(NotificationKind::TaskFailed),
        other if !other.is_empty() => Ok(NotificationKind::Custom(other.to_string())),
        _ => anyhow::bail!("notification kind cannot be empty"),
    }
}

pub(crate) fn resolve_model_edit_tools(
    models: &std::collections::HashMap<roder_api::ModelRef, roder_config::ModelConfig>,
) -> anyhow::Result<std::collections::HashMap<roder_api::ModelRef, String>> {
    let mut edit_tools = std::collections::HashMap::new();
    for (model, cfg) in models {
        let Some(edit_tool) = cfg.edit_tool.as_deref().map(str::trim) else {
            continue;
        };
        if edit_tool.is_empty() {
            continue;
        }
        validate_edit_tool(edit_tool)?;
        edit_tools.insert(model.clone(), edit_tool.to_string());
    }
    Ok(edit_tools)
}

pub(crate) fn resolve_model_parallel_tool_calls(
    models: &std::collections::HashMap<roder_api::ModelRef, roder_config::ModelConfig>,
) -> std::collections::HashMap<roder_api::ModelRef, bool> {
    models
        .iter()
        .filter_map(|(model, cfg)| {
            cfg.parallel_tool_calls
                .map(|parallel| (model.clone(), parallel))
        })
        .collect()
}

pub(crate) fn resolve_policy_mode(
    options: &CliOptions,
    cfg: &roder_config::Config,
) -> anyhow::Result<PolicyMode> {
    if let Some(mode) = options.policy_mode {
        return Ok(mode);
    }
    cfg.policy_modes
        .as_ref()
        .and_then(|policy| policy.default.as_deref())
        .map(parse_policy_mode)
        .transpose()
        // Roder runs in Bypass unless a stricter mode is configured.
        .map(|mode| mode.unwrap_or(PolicyMode::Bypass))
}

pub(crate) fn resolve_runtime_profile(
    options: &CliOptions,
    cfg: &roder_config::Config,
) -> anyhow::Result<RuntimeProfile> {
    if let Some(profile) = options.runtime_profile {
        return Ok(profile);
    }
    cfg.runtime_profile
        .as_deref()
        .map(parse_runtime_profile)
        .transpose()
        .map(|profile| profile.unwrap_or_default())
}

pub(crate) fn resolve_speed_policy_config(
    cfg: Option<&roder_config::SpeedPolicyConfig>,
) -> RuntimeSpeedPolicyConfig {
    let mut speed_policy = RuntimeSpeedPolicyConfig::default();
    if let Some(cfg) = cfg {
        speed_policy.enabled = cfg.enabled;
        if let Some(reasoning) = &cfg.orientation_reasoning {
            speed_policy.orientation_reasoning = reasoning.clone();
        }
        if let Some(reasoning) = &cfg.execution_reasoning {
            speed_policy.execution_reasoning = reasoning.clone();
        }
        if let Some(reasoning) = &cfg.verification_reasoning {
            speed_policy.verification_reasoning = reasoning.clone();
        }
        if let Some(reasoning) = &cfg.recovery_reasoning {
            speed_policy.recovery_reasoning = reasoning.clone();
        }
    }
    speed_policy
}

pub(crate) fn resolve_inference_router_config(
    cfg: Option<&roder_config::InferenceRouterConfig>,
) -> anyhow::Result<RuntimeInferenceRouterConfig> {
    let Some(cfg) = cfg else {
        return Ok(RuntimeInferenceRouterConfig::disabled());
    };
    if !cfg.enabled {
        return Ok(RuntimeInferenceRouterConfig::disabled());
    }
    let router_id = cfg
        .router
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if router_id.is_none() {
        anyhow::bail!("inference_router.enabled requires inference_router.router");
    }
    match (&cfg.baseline_provider, &cfg.baseline_model) {
        (Some(provider), Some(model))
            if !provider.trim().is_empty() && !model.trim().is_empty() => {}
        (None, None) => {}
        _ => anyhow::bail!(
            "inference_router baseline requires both baseline_provider and baseline_model"
        ),
    };

    Ok(RuntimeInferenceRouterConfig {
        enabled: true,
        router_id,
    })
}

pub(crate) fn resolve_reliability_config(
    cfg: Option<&roder_config::ReliabilityConfig>,
    runtime_profile: RuntimeProfile,
) -> RuntimeReliabilityConfig {
    let mut reliability = RuntimeReliabilityConfig::default();
    // The eval profile favors loop persistence: continue past the consecutive
    // tool-failure limit and nudge once on an empty tool-call finalization.
    // Explicit `[reliability]` config keys below still override these defaults.
    if runtime_profile == RuntimeProfile::Eval {
        reliability.continue_on_failure_limit = true;
        reliability.empty_tool_call_nudges = 1;
    }
    if let Some(cfg) = cfg {
        if let Some(value) = cfg.max_consecutive_tool_failures {
            reliability.max_consecutive_tool_failures = value;
        }
        if let Some(value) = cfg.max_tool_failures_per_turn {
            reliability.max_tool_failures_per_turn = value;
        }
        reliability.max_model_calls_per_turn = cfg.max_model_calls_per_turn;
        if let Some(value) = cfg.continue_on_failure_limit {
            reliability.continue_on_failure_limit = value;
        }
        if let Some(value) = cfg.empty_tool_call_nudges {
            reliability.empty_tool_call_nudges = value;
        }
        if let Some(value) = cfg.provider_retry_max_attempts {
            reliability.provider_retry_max_attempts = value;
        }
        if let Some(value) = cfg.provider_retry_initial_backoff_ms {
            reliability.provider_retry_initial_backoff_ms = value;
        }
        if let Some(value) = cfg.provider_retry_backoff_factor {
            reliability.provider_retry_backoff_factor = value;
        }
        if !cfg.provider_retry_status_codes.is_empty() {
            reliability.provider_retry_status_codes = cfg.provider_retry_status_codes.clone();
        }
        if let Some(value) = cfg.retry_empty_provider_body {
            reliability.retry_empty_provider_body = value;
        }
    }
    reliability
}

pub(crate) fn resolve_dynamic_workflows_config(
    cfg: Option<&roder_config::DynamicWorkflowsConfig>,
    one_shot: bool,
) -> RuntimeDynamicWorkflowConfig {
    let cfg = cfg.cloned().unwrap_or_default();
    RuntimeDynamicWorkflowConfig {
        enabled: cfg.enabled,
        limits: cfg.limits(),
        user_dir: Some(roder_config::dynamic_workflows::resolve_user_workflows_dir(
            &cfg,
        )),
        workspace_dir: roder_config::dynamic_workflows::resolve_workspace_workflows_dir(&cfg, None),
        data_dir: Some(roder_config::config_dir()),
        require_approval: cfg.approval.require_approval,
        allow_always: cfg.approval.allow_always_for_script_and_workspace,
        consent_ttl_seconds: cfg.approval.consent_ttl_seconds,
        // A one-shot run exits with its turn, and would take the workflow with it.
        background: !one_shot,
    }
}

pub(crate) fn model_profile_overrides_from_config(
    profiles: &std::collections::HashMap<
        roder_api::ModelRef,
        roder_config::ModelHarnessProfileConfig,
    >,
) -> ModelProfileOverrides {
    let profiles = profiles
        .iter()
        .map(|(model, profile)| {
            (
                model.clone(),
                ModelHarnessProfileOverride {
                    edit_tool: profile.edit_tool.clone(),
                    schema_policy: profile.schema_policy.clone(),
                    instruction_overlay: profile.instruction_overlay.clone(),
                    reasoning: profile
                        .reasoning
                        .as_ref()
                        .map(|reasoning| ModelProfileReasoningOverride {
                            orientation: reasoning.orientation.clone(),
                            execution: reasoning.execution.clone(),
                            verification: reasoning.verification.clone(),
                            recovery: reasoning.recovery.clone(),
                        })
                        .unwrap_or_default(),
                    parallel_tool_calls: profile.parallel_tool_calls,
                    auto_compact_token_limit: profile.auto_compact_token_limit,
                },
            )
        })
        .collect();
    ModelProfileOverrides { profiles }
}

pub(crate) async fn resolve_subagents_config(
    cfg: Option<&roder_config::SubagentsConfig>,
    default_provider: String,
    default_model: String,
    agent_swarm: roder_api::subagents::AgentSwarmConfig,
) -> anyhow::Result<Option<DefaultSubagentsConfig>> {
    let Some(cfg) = cfg else {
        return Ok(None);
    };
    if !cfg.enabled {
        return Ok(Some(DefaultSubagentsConfig {
            enabled: false,
            ..DefaultSubagentsConfig::default()
        }));
    }

    let load_config = AgentLoadConfig {
        user_dir: resolve_user_agent_dir(cfg),
        workspace_dir: resolve_workspace_agent_dir(cfg)?,
    };
    let definitions = load_agent_definitions(&load_config).await?;
    Ok(Some(DefaultSubagentsConfig {
        enabled: true,
        definitions,
        default_agent: trim_nonempty(cfg.default_agent.clone())
            .unwrap_or_else(|| DefaultSubagentsConfig::default().default_agent),
        default_provider: Some(default_provider),
        default_model,
        max_concurrent: cfg
            .max_concurrent
            .unwrap_or_else(|| DefaultSubagentsConfig::default().max_concurrent),
        max_depth: cfg
            .max_depth
            .unwrap_or_else(|| DefaultSubagentsConfig::default().max_depth),
        default_timeout_seconds: cfg
            .default_timeout_seconds
            .unwrap_or_else(|| DefaultSubagentsConfig::default().default_timeout_seconds),
        include_child_transcript: cfg.include_child_transcript,
        expose_per_type: cfg.expose_per_type,
        expose_agent_swarm: true,
        agent_swarm,
    }))
}

fn resolve_user_agent_dir(cfg: &roder_config::SubagentsConfig) -> Option<PathBuf> {
    cfg.disk
        .user_dir
        .as_deref()
        .map(expand_tilde)
        .or_else(roder_ext_subagents::default_user_agent_dir)
}

pub(crate) fn resolve_workspace_agent_dir(
    cfg: &roder_config::SubagentsConfig,
) -> anyhow::Result<Option<PathBuf>> {
    if let Some(path) = cfg.disk.workspace_dir.as_deref() {
        return Ok(Some(expand_tilde(path)));
    }
    Ok(None)
}

fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        home_dir().unwrap_or_else(|| path.to_path_buf())
    } else if let Some(rest) = text.strip_prefix("~/") {
        home_dir()
            .map(|home| home.join(rest))
            .unwrap_or_else(|| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
