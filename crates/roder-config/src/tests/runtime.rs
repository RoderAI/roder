use std::path::{Path, PathBuf};

use crate::overlay::apply_env_overrides_with;
use crate::*;

#[test]
fn agent_swarm_config_resolves_defaults_when_unset() {
    let resolved = resolve_agent_swarm_config_with(None, |_| None);
    assert_eq!(resolved, roder_api::subagents::AgentSwarmConfig::default());
}

#[test]
fn lifecycle_config_prefers_canonical_values_and_bounds_timeouts() {
    let lifecycle = LifecycleConfig {
        shutdown_drain_timeout_ms: Some(20_000),
        process_grace_timeout_ms: Some(500),
        process_kill_timeout_ms: Some(800),
        cancel_tasks_on_session_end: Some(false),
        max_completed_process_diagnostics: Some(500),
    };
    let legacy_tui = TuiConfig {
        shutdown_drain_timeout_ms: Some(4_000),
        ..TuiConfig::default()
    };
    let env = std::collections::HashMap::from([
        (RODER_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS_ENV, "9001"),
        (RODER_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS_ENV, "99999"),
        (RODER_LIFECYCLE_CANCEL_TASKS_ON_SESSION_END_ENV, "true"),
        (
            RODER_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS_ENV,
            "99999",
        ),
        ("RODER_SHUTDOWN_DRAIN_TIMEOUT_MS", "100"),
    ]);
    let resolved = resolve_lifecycle_config_with(Some(&lifecycle), Some(&legacy_tui), |key| {
        env.get(key).map(|value| value.to_string())
    });

    assert_eq!(resolved.shutdown_drain_timeout_ms, 9_001);
    assert_eq!(resolved.process_grace_timeout_ms, 9_001);
    assert_eq!(resolved.process_kill_timeout_ms, 800);
    assert!(resolved.cancel_tasks_on_session_end);
    assert_eq!(
        resolved.max_completed_process_diagnostics,
        MAX_LIFECYCLE_COMPLETED_PROCESS_DIAGNOSTICS
    );
}

#[test]
fn lifecycle_config_uses_legacy_shutdown_only_when_canonical_is_absent() {
    let legacy_tui = TuiConfig {
        shutdown_drain_timeout_ms: Some(3_000),
        ..TuiConfig::default()
    };
    let resolved = resolve_lifecycle_config_with(None, Some(&legacy_tui), |key| {
        (key == "RODER_SHUTDOWN_DRAIN_TIMEOUT_MS").then(|| "4000".to_string())
    });
    assert_eq!(resolved.shutdown_drain_timeout_ms, 4_000);

    let lifecycle = LifecycleConfig {
        shutdown_drain_timeout_ms: Some(2_000),
        ..LifecycleConfig::default()
    };
    let resolved = resolve_lifecycle_config_with(Some(&lifecycle), Some(&legacy_tui), |key| {
        (key == "RODER_SHUTDOWN_DRAIN_TIMEOUT_MS").then(|| "4000".to_string())
    });
    assert_eq!(resolved.shutdown_drain_timeout_ms, 2_000);
}

#[test]
fn agent_swarm_config_overlays_block_then_env_then_clamps() {
    let config = AgentSwarmConfig {
        max_subagents: Some(64),
        initial_launch_limit: Some(3),
        launch_interval_ms: Some(200),
        max_concurrency: Some(8),
        child_timeout_seconds: Some(45),
        rate_limit_max_retries: Some(2),
        rate_limit_base_backoff_ms: Some(1000),
        rate_limit_shrink_interval_ms: Some(1500),
        rate_limit_recovery_interval_ms: Some(90_000),
    };
    let env: std::collections::HashMap<&str, &str> = [
        (RODER_AGENT_SWARM_MAX_SUBAGENTS_ENV, "9001"),
        (RODER_AGENT_SWARM_MAX_CONCURRENCY_ENV, "2"),
        (RODER_AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_ENV, "5"),
        (
            RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS_ENV,
            "60000",
        ),
    ]
    .into_iter()
    .collect();
    let resolved = resolve_agent_swarm_config_with(Some(&config), |key| {
        env.get(key).map(|value| value.to_string())
    });
    // env beat the block value, then clamp held the hard cap.
    assert_eq!(
        resolved.max_subagents,
        roder_api::subagents::AGENT_SWARM_MAX_SUBAGENTS
    );
    assert_eq!(resolved.initial_launch_limit, 3);
    assert_eq!(resolved.launch_interval_ms, 200);
    assert_eq!(resolved.max_concurrency, Some(2));
    assert_eq!(resolved.child_timeout_seconds, Some(45));
    // env (5) overrode the block value (2) for rate-limit retries; the
    // block value still drives the base backoff.
    assert_eq!(resolved.rate_limit_max_retries, 5);
    assert_eq!(resolved.rate_limit_base_backoff_ms, 1000);
    // the block value drives the shrink interval; env (60s) overrode the
    // block recovery window (90s).
    assert_eq!(resolved.rate_limit_shrink_interval_ms, 1500);
    assert_eq!(resolved.rate_limit_recovery_interval_ms, 60_000);
}

#[test]
fn agent_swarm_config_deserializes_from_toml() {
    let config: Config = toml::from_str(
        r#"
        [agent_swarm]
        max_subagents = 32
        max_concurrency = 4
        launch_interval_ms = 250
        "#,
    )
    .unwrap();
    let block = config.agent_swarm.expect("agent_swarm block");
    assert_eq!(block.max_subagents, Some(32));
    assert_eq!(block.max_concurrency, Some(4));
    assert_eq!(block.launch_interval_ms, Some(250));
    let resolved = resolve_agent_swarm_config_with(Some(&block), |_| None);
    assert_eq!(resolved.max_subagents, 32);
    assert_eq!(resolved.max_concurrency, Some(4));
}

#[test]
fn deserializes_subagents_config() {
    let config: Config = toml::from_str(
        r#"
        [subagents]
        enabled = true
        default_agent = "explore"
        default_timeout_seconds = 90
        max_concurrent = 3
        max_depth = 2
        include_child_transcript = true
        expose_per_type = true

        [subagents.disk]
        user_dir = "~/.roder/agents"
        workspace_dir = ".roder/agents"
        "#,
    )
    .unwrap();

    let subagents = config.subagents.unwrap();
    assert!(subagents.enabled);
    assert_eq!(subagents.default_agent.as_deref(), Some("explore"));
    assert_eq!(subagents.default_timeout_seconds, Some(90));
    assert_eq!(subagents.max_concurrent, Some(3));
    assert_eq!(subagents.max_depth, Some(2));
    assert!(subagents.include_child_transcript);
    assert!(subagents.expose_per_type);
    assert_eq!(
        subagents.disk.workspace_dir.as_deref(),
        Some(Path::new(".roder/agents"))
    );
}

#[test]
fn subagent_env_overrides_apply_without_mutating_process_env() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_SUBAGENTS_DEFAULT" => Some("review".to_string()),
        "RODER_SUBAGENTS_MAX_DEPTH" => Some("4".to_string()),
        "RODER_LIVE_SUBAGENTS" => Some("true".to_string()),
        _ => None,
    });

    let subagents = config.subagents.unwrap();
    assert_eq!(subagents.default_agent.as_deref(), Some("review"));
    assert_eq!(subagents.max_depth, Some(4));
    assert!(subagents.live_test);
}

#[test]
fn legacy_plan_config_migrates_to_default_without_inheriting_auto_approvals() {
    let config: Config = toml::from_str(
        r#"
        [policy_modes]
        default = "plan"
        warn_on_bypass = false
        plan_blocks_network = true
        exit_plan_requires_summary = true

        [policy_modes.auto_approve]
        plan = ["*"]
        accept_all = ["fs.write", "fs.edit"]
        bypass = ["*"]
        "#,
    )
    .unwrap();

    let policy_modes = config.policy_modes.unwrap();
    assert_eq!(policy_modes.default.as_deref(), Some("default"));
    assert_eq!(policy_modes.warn_on_bypass, Some(false));
    assert!(policy_modes.auto_approve.default.is_empty());
    assert_eq!(
        policy_modes.auto_approve.accept_all,
        vec!["fs.write".to_string(), "fs.edit".to_string()]
    );
}

#[test]
fn deserializes_legacy_accept_edits_auto_approve_config() {
    let config: Config = toml::from_str(
        r#"
        [policy_modes.auto_approve]
        accept_edits = ["shell"]
        "#,
    )
    .unwrap();

    assert_eq!(
        config.policy_modes.unwrap().auto_approve.accept_all,
        vec!["shell".to_string()]
    );
}

#[test]
fn policy_mode_env_overrides_apply_without_mutating_process_env() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_POLICY_MODE" => Some("bypass".to_string()),
        "RODER_WARN_ON_BYPASS" => Some("false".to_string()),
        _ => None,
    });

    let policy_modes = config.policy_modes.unwrap();
    assert_eq!(policy_modes.default.as_deref(), Some("bypass"));
    assert_eq!(policy_modes.warn_on_bypass, Some(false));
}

#[test]
fn runtime_profile_env_override_applies_without_mutating_process_env() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_RUNTIME_PROFILE" => Some("eval".to_string()),
        _ => None,
    });

    assert_eq!(config.runtime_profile.as_deref(), Some("eval"));
}

#[test]
fn speed_policy_config_parses_tunable_thresholds() {
    let config: Config = toml::from_str(
        r#"
        [speed_policy]
        enabled = true
        orientation_reasoning = "high"
        execution_reasoning = "low"
        verification_reasoning = "high"
        recovery_reasoning = "medium"
        eval_deadline_seconds = 600
        "#,
    )
    .unwrap();

    let speed = config.speed_policy.unwrap();
    assert!(speed.enabled);
    assert_eq!(speed.orientation_reasoning.as_deref(), Some("high"));
    assert_eq!(speed.execution_reasoning.as_deref(), Some("low"));
    assert_eq!(speed.verification_reasoning.as_deref(), Some("high"));
    assert_eq!(speed.recovery_reasoning.as_deref(), Some("medium"));
    assert_eq!(speed.eval_deadline_seconds, Some(600));
}

#[test]
fn reliability_config_parses_failure_limits_and_retry_policy() {
    let config: Config = toml::from_str(
        r#"
        [reliability]
        max_consecutive_tool_failures = 4
        max_tool_failures_per_turn = 8
        max_model_calls_per_turn = 20
        continue_on_failure_limit = true
        empty_tool_call_nudges = 2
        provider_retry_max_attempts = 5
        provider_retry_initial_backoff_ms = 250
        provider_retry_backoff_factor = 3
        provider_retry_status_codes = [429, 503]
        retry_empty_provider_body = false
        "#,
    )
    .unwrap();

    let reliability = config.reliability.unwrap();
    assert_eq!(reliability.max_consecutive_tool_failures, Some(4));
    assert_eq!(reliability.max_tool_failures_per_turn, Some(8));
    assert_eq!(reliability.max_model_calls_per_turn, Some(20));
    assert_eq!(reliability.continue_on_failure_limit, Some(true));
    assert_eq!(reliability.empty_tool_call_nudges, Some(2));
    assert_eq!(reliability.provider_retry_max_attempts, Some(5));
    assert_eq!(reliability.provider_retry_initial_backoff_ms, Some(250));
    assert_eq!(reliability.provider_retry_backoff_factor, Some(3));
    assert_eq!(reliability.provider_retry_status_codes, vec![429, 503]);
    assert_eq!(reliability.retry_empty_provider_body, Some(false));
}

#[test]
fn automations_config_defaults_keep_scheduler_disabled() {
    let config = AppServerAutomationsConfig::default();

    assert!(!config.enabled);
    assert_eq!(config.server_id, "desktop-main");
    assert_eq!(config.server_role, "desktop");
    assert_eq!(
        config.store_path,
        crate::config_dir().join("automations.sqlite3")
    );
    assert_eq!(config.tick_seconds, 30);
    assert_eq!(config.lease_seconds, 900);
    assert_eq!(config.max_due_per_tick, 10);
    assert!(config.run_missed_on_startup);
    assert!(config.read_api_when_disabled);
    assert!(config.allowed_project_roots.is_empty());
}

#[test]
fn automations_env_overrides_enable_selected_app_server() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_AUTOMATIONS_ENABLED" => Some("1".to_string()),
        "RODER_AUTOMATIONS_SERVER_ID" => Some("desktop-main".to_string()),
        "RODER_AUTOMATIONS_SERVER_ROLE" => Some("desktop".to_string()),
        "RODER_AUTOMATIONS_STORE" => Some("/tmp/automations.sqlite3".to_string()),
        _ => None,
    });

    let automations = &config.app_server.unwrap().automations;
    assert!(automations.enabled);
    assert_eq!(automations.server_id, "desktop-main");
    assert_eq!(automations.server_role, "desktop");
    assert_eq!(
        automations.store_path,
        PathBuf::from("/tmp/automations.sqlite3")
    );
}

#[test]
fn deserializes_tui_keymap_config() {
    let config: Config = toml::from_str(
        r#"
        [tui.keymap]
        "palette/open" = ["ctrl+k"]
        "selection/copy" = ["y"]
        "#,
    )
    .unwrap();

    let keymap = config.tui.unwrap().keymap;
    assert_eq!(
        keymap.get("palette/open"),
        Some(&vec!["ctrl+k".to_string()])
    );
    assert_eq!(keymap.get("selection/copy"), Some(&vec!["y".to_string()]));
}

#[test]
fn deserializes_agent_teams_config() {
    let config: Config = toml::from_str(
        r#"
        [agent_teams]
        enabled = true
        display_mode = "in_process"
        default_teammate_model = "lead"
        require_plan_approval = true
        max_teammates = 4

        [agent_teams.split_panes]
        reuse_existing_tmux_session = false
        tmux_command = "tmux-custom"
        iterm2_command = "it2-custom"
        "#,
    )
    .unwrap();

    let teams = config.agent_teams.unwrap();
    assert!(teams.enabled);
    assert_eq!(
        teams.display_mode,
        roder_api::teams::AgentTeamDisplayMode::InProcess
    );
    assert_eq!(teams.default_teammate_model.as_deref(), Some("lead"));
    assert!(teams.require_plan_approval);
    assert_eq!(teams.max_teammates, Some(4));
    assert!(!teams.split_panes.reuse_existing_tmux_session);
    assert_eq!(
        teams.split_panes.tmux_command.as_deref(),
        Some("tmux-custom")
    );
    assert_eq!(
        teams.split_panes.iterm2_command.as_deref(),
        Some("it2-custom")
    );
}

#[test]
fn remote_runner_config_deserializes_and_serializes_secret_env_refs() {
    let config: Config = toml::from_str(
        r#"
        [remote_runners]
        enabled = true
        default_destination = "docker-dev"

        [remote_runners.destinations.docker-dev]
        provider = "docker"
        config = { image = "rust:latest" }
        secret_env = { DOCKER_TOKEN = "RODER_DOCKER_TOKEN" }
        "#,
    )
    .unwrap();

    let remote = config.remote_runners.unwrap();
    assert!(remote.enabled);
    assert_eq!(remote.default_destination.as_deref(), Some("docker-dev"));
    let destination = remote.destinations.get("docker-dev").unwrap();
    assert_eq!(destination.provider, "docker");
    assert_eq!(
        destination
            .secret_env
            .get("DOCKER_TOKEN")
            .map(String::as_str),
        Some("RODER_DOCKER_TOKEN")
    );

    let encoded = toml::to_string(&remote).unwrap();
    assert!(encoded.contains("RODER_DOCKER_TOKEN"));
    assert!(!encoded.contains("actual-secret-value"));
}

#[test]
fn remote_runner_env_override_selects_destination() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_REMOTE_RUNNER" => Some("unix-local".to_string()),
        _ => None,
    });

    let remote = config.remote_runners.unwrap();
    assert!(remote.enabled);
    assert_eq!(remote.default_destination.as_deref(), Some("unix-local"));
}
