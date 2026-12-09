use std::path::PathBuf;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::inference::RuntimeProfile;

use crate::bootstrap::runtime_config::{
    resolve_inference_router_config, resolve_reliability_config, resolve_speed_policy_config,
    resolve_subagents_config, resolve_workspace_agent_dir,
};
use crate::bootstrap::tools_and_runners::resolve_remote_runner_destination;
use crate::bootstrap::web_search::resolve_web_search_config;
use crate::subcommands::tasks_ps::process_cli_row;

#[test]
fn speed_policy_config_maps_to_runtime_thresholds() {
    let cfg = roder_config::SpeedPolicyConfig {
        enabled: false,
        orientation_reasoning: Some("high".to_string()),
        execution_reasoning: Some("minimal".to_string()),
        verification_reasoning: Some("xhigh".to_string()),
        recovery_reasoning: Some("medium".to_string()),
        eval_deadline_seconds: Some(600),
    };

    let resolved = resolve_speed_policy_config(Some(&cfg));
    assert!(!resolved.enabled);
    assert_eq!(resolved.orientation_reasoning, "high");
    assert_eq!(resolved.execution_reasoning, "minimal");
    assert_eq!(resolved.verification_reasoning, "xhigh");
    assert_eq!(resolved.recovery_reasoning, "medium");
}

#[test]
fn inference_router_config_defaults_to_disabled() {
    let resolved = resolve_inference_router_config(None).unwrap();

    assert!(!resolved.enabled);
    assert!(!resolved.is_active());
}

#[test]
fn inference_router_config_resolves_active_router() {
    let cfg = roder_config::InferenceRouterConfig {
        enabled: true,
        router: Some("local-adaptive".to_string()),
        profile: Some("coding".to_string()),
        baseline_provider: Some("codex".to_string()),
        baseline_model: Some("gpt-5.5".to_string()),
        ..roder_config::InferenceRouterConfig::default()
    };

    let resolved = resolve_inference_router_config(Some(&cfg)).unwrap();

    assert!(resolved.enabled);
    assert!(resolved.is_active());
    assert_eq!(resolved.router_id.as_deref(), Some("local-adaptive"));
}

#[test]
fn inference_router_enabled_requires_router_id() {
    let cfg = roder_config::InferenceRouterConfig {
        enabled: true,
        ..roder_config::InferenceRouterConfig::default()
    };

    let err = resolve_inference_router_config(Some(&cfg)).unwrap_err();

    assert!(
        err.to_string()
            .contains("inference_router.enabled requires inference_router.router")
    );
}

#[test]
fn inference_router_baseline_requires_provider_and_model() {
    let cfg = roder_config::InferenceRouterConfig {
        enabled: true,
        router: Some("local-adaptive".to_string()),
        baseline_provider: Some("codex".to_string()),
        baseline_model: None,
        ..roder_config::InferenceRouterConfig::default()
    };

    let err = resolve_inference_router_config(Some(&cfg)).unwrap_err();

    assert!(
        err.to_string()
            .contains("baseline requires both baseline_provider and baseline_model")
    );
}

#[test]
fn web_search_defaults_to_codex_hosted_cached() {
    let resolved = resolve_web_search_config(None).unwrap();

    assert!(resolved.external.is_none());
    assert_eq!(
        resolved.hosted.mode,
        roder_api::inference::HostedWebSearchMode::Cached
    );
}

#[test]
fn web_search_live_mode_uses_codex_hosted_live() {
    let cfg = roder_config::WebSearchConfig {
        mode: Some("live".to_string()),
        ..roder_config::WebSearchConfig::default()
    };

    let resolved = resolve_web_search_config(Some(&cfg)).unwrap();

    assert!(resolved.external.is_none());
    assert_eq!(
        resolved.hosted.mode,
        roder_api::inference::HostedWebSearchMode::Live
    );
}

#[test]
fn web_search_external_mode_uses_local_router() {
    let cfg = roder_config::WebSearchConfig {
        mode: Some("external".to_string()),
        provider: Some("tavily".to_string()),
        tavily: roder_config::WebSearchProviderConfig {
            api_key: Some("secret".to_string()),
            ..roder_config::WebSearchProviderConfig::default()
        },
        ..roder_config::WebSearchConfig::default()
    };

    let resolved = resolve_web_search_config(Some(&cfg)).unwrap();

    assert!(resolved.external.is_some());
    assert_eq!(
        resolved.hosted.mode,
        roder_api::inference::HostedWebSearchMode::Disabled
    );
}

#[test]
fn web_search_disabled_mode_disables_hosted_and_external() {
    let cfg = roder_config::WebSearchConfig {
        mode: Some("disabled".to_string()),
        ..roder_config::WebSearchConfig::default()
    };

    let resolved = resolve_web_search_config(Some(&cfg)).unwrap();

    assert!(resolved.external.is_none());
    assert_eq!(
        resolved.hosted.mode,
        roder_api::inference::HostedWebSearchMode::Disabled
    );
}

#[tokio::test]
async fn subagents_config_loads_agent_definitions_from_disk() {
    let root = std::env::temp_dir()
        .join(format!("roder-cli-subagents-{}", std::process::id()))
        .join("loads");
    let user_dir = root.join("user");
    let workspace_dir = root.join("workspace");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::create_dir_all(&workspace_dir).unwrap();
    std::fs::write(
        user_dir.join("explore.md"),
        r#"---
name: explore
description: Explore the workspace
tools: [echo]
---

Report findings.
"#,
    )
    .unwrap();

    let cfg = roder_config::SubagentsConfig {
        enabled: true,
        default_agent: Some("explore".to_string()),
        disk: roder_config::SubagentsDiskConfig {
            user_dir: Some(user_dir),
            workspace_dir: Some(workspace_dir),
        },
        ..roder_config::SubagentsConfig::default()
    };

    let resolved = resolve_subagents_config(
        Some(&cfg),
        PROVIDER_MOCK.to_string(),
        "mock".to_string(),
        roder_api::subagents::AgentSwarmConfig::default(),
    )
    .await
    .unwrap()
    .unwrap();

    assert!(resolved.enabled);
    assert_eq!(resolved.default_agent, "explore");
    assert_eq!(resolved.definitions.len(), 1);
    assert_eq!(resolved.definitions[0].agent_type, "explore");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn subagents_do_not_default_to_workspace_roder_dir() {
    let cfg = roder_config::SubagentsConfig {
        enabled: true,
        disk: roder_config::SubagentsDiskConfig {
            user_dir: None,
            workspace_dir: None,
        },
        ..roder_config::SubagentsConfig::default()
    };

    assert!(resolve_workspace_agent_dir(&cfg).unwrap().is_none());
}

#[tokio::test]
async fn subagents_disabled_config_skips_loading() {
    let cfg = roder_config::SubagentsConfig {
        enabled: false,
        disk: roder_config::SubagentsDiskConfig {
            user_dir: Some(PathBuf::from("/definitely/not/a/real/agent/dir")),
            workspace_dir: Some(PathBuf::from("/definitely/not/a/real/workspace/dir")),
        },
        ..roder_config::SubagentsConfig::default()
    };

    let resolved = resolve_subagents_config(
        Some(&cfg),
        PROVIDER_MOCK.to_string(),
        "mock".to_string(),
        roder_api::subagents::AgentSwarmConfig::default(),
    )
    .await
    .unwrap()
    .unwrap();

    assert!(!resolved.enabled);
    assert!(resolved.definitions.is_empty());
}

#[test]
fn remote_runner_disabled_defaults_to_local_filesystem() {
    let cfg = roder_config::RemoteRunnersConfig {
        enabled: false,
        default_destination: Some("docker".to_string()),
        destinations: std::collections::HashMap::new(),
    };

    let resolved = resolve_remote_runner_destination(Some(&cfg)).unwrap();

    assert!(resolved.is_none());
}

#[test]
fn remote_runner_resolves_unix_local_env_style_destination() {
    let cfg = roder_config::RemoteRunnersConfig {
        enabled: true,
        default_destination: Some("unix-local".to_string()),
        destinations: std::collections::HashMap::new(),
    };

    let resolved = resolve_remote_runner_destination(Some(&cfg))
        .unwrap()
        .unwrap();

    assert_eq!(resolved.id, "unix-local");
    assert_eq!(resolved.provider_id, "unix-local");
}

#[test]
fn remote_runner_resolves_configured_destination_without_secret_values() {
    let mut destinations = std::collections::HashMap::new();
    destinations.insert(
        "docker-dev".to_string(),
        roder_config::RemoteRunnerDestinationConfig {
            provider: "docker".to_string(),
            config: serde_json::json!({ "image": "rust:latest" }),
            secret_env: std::collections::HashMap::from([(
                "DOCKER_TOKEN".to_string(),
                "RODER_DOCKER_TOKEN".to_string(),
            )]),
        },
    );
    let cfg = roder_config::RemoteRunnersConfig {
        enabled: true,
        default_destination: Some("docker-dev".to_string()),
        destinations,
    };

    let resolved = resolve_remote_runner_destination(Some(&cfg))
        .unwrap()
        .unwrap();

    assert_eq!(resolved.id, "docker-dev");
    assert_eq!(resolved.provider_id, "docker");
    assert_eq!(resolved.config["image"], "rust:latest");
}

#[test]
fn remote_runner_rejects_unknown_destination_and_raw_secret_keys() {
    let cfg = roder_config::RemoteRunnersConfig {
        enabled: true,
        default_destination: Some("missing".to_string()),
        destinations: std::collections::HashMap::new(),
    };
    let err = resolve_remote_runner_destination(Some(&cfg)).unwrap_err();
    assert!(
        err.to_string()
            .contains("unknown remote runner destination")
    );

    let mut destinations = std::collections::HashMap::new();
    destinations.insert(
        "docker-dev".to_string(),
        roder_config::RemoteRunnerDestinationConfig {
            provider: "docker".to_string(),
            config: serde_json::json!({ "api_key": "secret" }),
            secret_env: std::collections::HashMap::new(),
        },
    );
    let cfg = roder_config::RemoteRunnersConfig {
        enabled: true,
        default_destination: Some("docker-dev".to_string()),
        destinations,
    };
    let err = resolve_remote_runner_destination(Some(&cfg)).unwrap_err();
    assert!(err.to_string().contains("secret_env"));
}

#[test]
fn ps_cli_row_contains_process_state_origin_and_command() {
    let process = roder_api::processes::ProcessDescriptor {
        process_id: "process-1".to_string(),
        origin: roder_api::processes::ProcessOrigin::CommandExec,
        state: roder_api::processes::ProcessState::Running,
        command: vec!["sleep".to_string(), "10".to_string()],
        command_summary: "sleep 10".to_string(),
        cwd: None,
        pid: None,
        task_id: Some("task-1".to_string()),
        thread_id: None,
        turn_id: None,
        runner_destination_id: None,
        runner_session_id: None,
        stoppable: true,
        started_at: time::OffsetDateTime::UNIX_EPOCH,
        updated_at: time::OffsetDateTime::UNIX_EPOCH,
        stdout_tail: None,
        stderr_tail: None,
    };

    let row = process_cli_row(&process);

    assert!(row.contains("process-1"));
    assert!(row.contains("running"));
    assert!(row.contains("CommandExec"));
    assert!(row.contains("sleep 10"));
}

#[test]
fn eval_profile_enables_loop_persistence_by_default() {
    let reliability = resolve_reliability_config(None, RuntimeProfile::Eval);
    assert_eq!(reliability.continue_on_failure_limit, Some(true));
    assert_eq!(reliability.empty_tool_call_nudges, 1);
}

#[test]
fn non_eval_profiles_keep_loop_persistence_disabled_by_default() {
    for profile in [RuntimeProfile::Interactive, RuntimeProfile::NonInteractive] {
        let reliability = resolve_reliability_config(None, profile);
        assert_eq!(reliability.continue_on_failure_limit, None);
        assert_eq!(reliability.empty_tool_call_nudges, 0);
    }
}

#[test]
fn continue_on_failure_limit_false_stops_interactive_turns() {
    let interactive = resolve_reliability_config(None, RuntimeProfile::Interactive);
    assert!(interactive.continues_on_failure_limit(true));
    let cfg = roder_config::ReliabilityConfig {
        max_consecutive_tool_failures: None,
        max_tool_failures_per_turn: None,
        max_model_calls_per_turn: None,
        continue_on_failure_limit: Some(false),
        empty_tool_call_nudges: None,
        provider_retry_max_attempts: None,
        provider_retry_initial_backoff_ms: None,
        provider_retry_backoff_factor: None,
        provider_retry_status_codes: Vec::new(),
        retry_empty_provider_body: None,
    };
    let interactive = resolve_reliability_config(Some(&cfg), RuntimeProfile::Interactive);
    assert!(!interactive.continues_on_failure_limit(true));
}

#[test]
fn explicit_reliability_config_overrides_eval_profile_defaults() {
    let cfg = roder_config::ReliabilityConfig {
        max_consecutive_tool_failures: None,
        max_tool_failures_per_turn: None,
        max_model_calls_per_turn: None,
        continue_on_failure_limit: Some(false),
        empty_tool_call_nudges: Some(0),
        provider_retry_max_attempts: None,
        provider_retry_initial_backoff_ms: None,
        provider_retry_backoff_factor: None,
        provider_retry_status_codes: Vec::new(),
        retry_empty_provider_body: None,
    };
    let reliability = resolve_reliability_config(Some(&cfg), RuntimeProfile::Eval);
    assert_eq!(reliability.continue_on_failure_limit, Some(false));
    assert_eq!(reliability.empty_tool_call_nudges, 0);
}
