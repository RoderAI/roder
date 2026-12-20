use std::path::Path;

use roder_api::ModelRef;
use roder_api::inference::RuntimeProfile;
use roder_api::policy_mode::PolicyMode;
use roder_protocol::{JsonRpcError, JsonRpcResponse};
use roder_tui::TuiStartup;

use crate::acp;
use crate::args::{
    Backend, CliOptions, decode_response, extract_global_config_dir, parse_cli_options,
    resolve_effective_backend_and_model, selected_agent_backend, startup_model,
};
use crate::bootstrap::runtime_config::{resolve_policy_mode, resolve_runtime_profile};
#[cfg(feature = "browser-use")]
use crate::bootstrap::tools_and_runners::resolve_browser_use_config;
use crate::exec;
use crate::subcommands::auth::{AuthProviderKind, auth_provider_kind};
#[cfg(feature = "kimi-code")]
use crate::subcommands::auth::{KimiCodeLoginMode, parse_kimi_code_login_mode};
use crate::subcommands::workflow_team_roadmap::roadmap_tui_plan_path;

#[test]
fn agent_backend_selection_is_explicit() {
    let options = parse_cli_options(&[
        "--backend=codex".into(),
        "--model".into(),
        "codex/openai/gpt-6-sol".into(),
        "resume".into(),
        "thread-123".into(),
    ])
    .unwrap();
    assert_eq!(options.backend, Backend::Codex);
    assert_eq!(
        options.model_ref,
        Some(ModelRef::parse("codex/openai/gpt-6-sol").unwrap())
    );
    assert_eq!(
        options.startup,
        TuiStartup::ResumeThread("thread-123".into())
    );
    assert!(parse_cli_options(&["--backend=unknown".into()]).is_err());
}

#[test]
fn canonical_model_ref_infers_backend_and_detects_conflicts() {
    let codex =
        parse_cli_options(&["--model".into(), "codex/openai/gpt-6.2-astra".into()]).unwrap();
    assert_eq!(codex.backend, Backend::Codex);
    assert_eq!(
        codex.model_ref,
        Some(ModelRef::parse("codex/openai/gpt-6.2-astra").unwrap())
    );

    let pi = parse_cli_options(&["--model=pi/anthropic/claude-sonnet-4-5".into()]).unwrap();
    assert_eq!(pi.backend, Backend::Pi);
    assert_eq!(
        pi.model_ref,
        Some(ModelRef::parse("pi/anthropic/claude-sonnet-4-5").unwrap())
    );

    let native = parse_cli_options(&["--model=roder/anthropic/claude-sonnet-5".into()]).unwrap();
    assert_eq!(native.backend, Backend::Roder);
    assert_eq!(
        native.model_ref,
        Some(ModelRef::parse("roder/anthropic/claude-sonnet-5").unwrap())
    );

    let conflict = parse_cli_options(&[
        "--backend".into(),
        "codex".into(),
        "--model".into(),
        "pi/anthropic/claude-sonnet-4-5".into(),
    ])
    .unwrap_err()
    .to_string();
    assert!(conflict.contains("conflicts with"), "{conflict}");

    assert!(parse_cli_options(&["--model=gpt-6.2-astra".into()]).is_err());

    let mut from_cfg = CliOptions::default();
    let cfg = roder_config::Config {
        model: Some("codex/openai/gpt-6.2-astra".into()),
        ..roder_config::Config::default()
    };
    resolve_effective_backend_and_model(&mut from_cfg, &cfg).unwrap();
    assert_eq!(from_cfg.backend, Backend::Codex);
    assert_eq!(
        from_cfg.model_ref,
        Some(ModelRef::parse("codex/openai/gpt-6.2-astra").unwrap())
    );
}

#[cfg(feature = "base")]
#[test]
fn base_backend_picker_includes_antigravity() {
    assert!(
        crate::args::built_in_agent_backends()
            .contains(&roder_tui::AgentBackendChoice::Antigravity)
    );
}

#[cfg(feature = "antigravity")]
#[test]
fn antigravity_backend_accepts_both_flag_forms_and_model() {
    for args in [
        vec![
            "--backend".into(),
            "antigravity".into(),
            "--model=antigravity/google/gemini-model".into(),
        ],
        vec![
            "--backend=antigravity".into(),
            "--model".into(),
            "antigravity/google/gemini-model".into(),
        ],
    ] {
        let options = parse_cli_options(&args).unwrap();
        assert_eq!(options.backend, Backend::Antigravity);
        assert_eq!(
            options.model_ref,
            Some(ModelRef::parse("antigravity/google/gemini-model").unwrap())
        );
    }
    assert!(parse_cli_options(&["--backend".into()]).is_err());
    assert!(parse_cli_options(&["--backend=antigravity".into(), "--model".into()]).is_err());
    assert_eq!(
        auth_provider_kind("Antigravity").unwrap(),
        AuthProviderKind::Antigravity
    );
}

#[test]
fn external_backends_have_independent_startup_models() {
    #[cfg(feature = "antigravity")]
    let backends = [
        (Backend::Codex, "codex/openai/chosen-model"),
        (Backend::ClaudeCode, "claude-code/anthropic/sonnet"),
        (Backend::Pi, "pi/anthropic/claude-sonnet-4-5"),
        (Backend::Antigravity, "antigravity/google/gemini-model"),
    ];
    #[cfg(not(feature = "antigravity"))]
    let backends = [
        (Backend::Codex, "codex/openai/chosen-model"),
        (Backend::ClaudeCode, "claude-code/anthropic/sonnet"),
        (Backend::Pi, "pi/anthropic/claude-sonnet-4-5"),
    ];
    for (backend, raw_ref) in backends {
        let model_ref = ModelRef::parse(raw_ref).unwrap();
        assert_eq!(
            startup_model(backend, Some(&model_ref), "native-model".into()),
            raw_ref
        );
        assert_eq!(startup_model(backend, None, "native-model".into()), "");
    }
    let native_ref = ModelRef::parse("roder/openai/gpt-6.2-astra").unwrap();
    assert_eq!(
        startup_model(Backend::Roder, Some(&native_ref), "native-model".into()),
        "roder/openai/gpt-6.2-astra"
    );
    let foreign_ref = ModelRef::parse("codex/openai/gpt-6.2-astra").unwrap();
    assert_eq!(
        startup_model(Backend::Roder, Some(&foreign_ref), "native-model".into()),
        "native-model"
    );
}

#[test]
fn external_backend_extensions_are_wired_without_starting_processes() {
    assert!(selected_agent_backend(Backend::Roder).unwrap().is_none());
    #[cfg(feature = "antigravity")]
    let backends = [
        (Backend::Codex, "codex"),
        (Backend::Pi, "pi"),
        (Backend::ClaudeCode, "claude-code"),
        (Backend::Antigravity, "antigravity"),
    ];
    #[cfg(not(feature = "antigravity"))]
    let backends = [
        (Backend::Codex, "codex"),
        (Backend::Pi, "pi"),
        (Backend::ClaudeCode, "claude-code"),
    ];
    for (selection, id) in backends {
        assert_eq!(selected_agent_backend(selection).unwrap().unwrap().id(), id);
    }
}

#[tokio::test]
async fn unsupported_commands_reject_external_backends_instead_of_falling_back() {
    #[cfg(feature = "antigravity")]
    let backends = ["codex", "claude-code", "pi", "antigravity"];
    #[cfg(not(feature = "antigravity"))]
    let backends = ["codex", "claude-code", "pi"];
    for backend in backends {
        for args in [
            vec!["--backend".into(), backend.into()],
            vec![format!("--backend={backend}")],
        ] {
            let error = acp::run_acp_cli(&args).await.unwrap_err().to_string();
            assert!(error.contains("does not support external agent backends"));
            let error = exec::parse_exec_cli(&args).unwrap_err().to_string();
            assert!(error.contains("does not support external agent backends"));
        }
    }
    assert!(exec::parse_exec_cli(&["--backend=roder".into(), "hello".into()]).is_ok());
    assert!(exec::parse_exec_cli(&["--model=roder/mock/mock".into(), "hello".into()]).is_ok());
    let err = exec::parse_exec_cli(&["--model=codex/openai/gpt-6.2-astra".into(), "hello".into()])
        .unwrap_err()
        .to_string();
    assert!(err.contains("does not support external agent backends"));
}

#[test]
fn auth_provider_aliases_route_to_distinct_backends() {
    assert_eq!(
        auth_provider_kind("codex").unwrap(),
        AuthProviderKind::Codex
    );
    assert_eq!(
        auth_provider_kind("supergrok").unwrap(),
        AuthProviderKind::SuperGrok
    );
    assert_eq!(
        auth_provider_kind("xai-oauth").unwrap(),
        AuthProviderKind::SuperGrok
    );
    #[cfg(feature = "kimi-code")]
    {
        assert_eq!(
            auth_provider_kind("kimi-code").unwrap(),
            AuthProviderKind::KimiCode
        );
        assert_eq!(
            auth_provider_kind("moonshot").unwrap(),
            AuthProviderKind::KimiCode
        );
    }
    assert!(auth_provider_kind("xai").is_err());
}

#[cfg(feature = "kimi-code")]
#[test]
fn kimi_code_login_args_select_oauth_or_api_key() {
    assert_eq!(
        parse_kimi_code_login_mode(&[]).unwrap(),
        KimiCodeLoginMode::OAuth
    );
    assert_eq!(
        parse_kimi_code_login_mode(&["--oauth".to_string()]).unwrap(),
        KimiCodeLoginMode::OAuth
    );
    assert_eq!(
        parse_kimi_code_login_mode(&["--api-key".to_string()]).unwrap(),
        KimiCodeLoginMode::ApiKey(None)
    );
    assert_eq!(
        parse_kimi_code_login_mode(&["--api-key".to_string(), "key".to_string()]).unwrap(),
        KimiCodeLoginMode::ApiKey(Some("key".to_string()))
    );
    assert!(parse_kimi_code_login_mode(&["--unknown".to_string()]).is_err());
}

#[cfg(feature = "browser-use")]
#[test]
fn browser_use_flag_enables_the_provider_over_config() {
    let options = parse_cli_options(&["--browser-use".to_string()]).unwrap();
    assert!(options.browser_use);
    assert!(!parse_cli_options(&[]).unwrap().browser_use);

    assert_eq!(resolve_browser_use_config(None, false), None);
    let configured = roder_config::BrowserUseConfig {
        headless: true,
        ..Default::default()
    };
    assert_eq!(resolve_browser_use_config(Some(&configured), false), None);
    let enabled = resolve_browser_use_config(Some(&configured), true).unwrap();
    assert!(enabled.enabled);
    assert!(enabled.headless, "config settings survive the flag");
    let from_config = roder_config::BrowserUseConfig {
        enabled: true,
        ..Default::default()
    };
    assert!(
        resolve_browser_use_config(Some(&from_config), false)
            .unwrap()
            .enabled
    );
}

#[test]
fn parses_policy_mode_cli_flags() {
    assert!(parse_cli_options(&["--mode".to_string(), "plan".to_string()]).is_err());
    assert!(parse_cli_options(&["--mode=plan".to_string()]).is_err());

    let options = parse_cli_options(&["--mode=accept-all".to_string()]).unwrap();
    assert_eq!(options.policy_mode, Some(PolicyMode::AcceptAll));

    let options = parse_cli_options(&["--mode=accept-edits".to_string()]).unwrap();
    assert_eq!(options.policy_mode, Some(PolicyMode::AcceptAll));

    let options = parse_cli_options(&["--yolo".to_string()]).unwrap();
    assert_eq!(options.policy_mode, Some(PolicyMode::Bypass));
}

#[test]
fn extracts_global_config_dir_before_subcommand_routing() {
    let (args, config_dir) = extract_global_config_dir(&[
        "--config-dir".to_string(),
        "/tmp/roder-alt".to_string(),
        "auth".to_string(),
        "status".to_string(),
    ])
    .unwrap();

    assert_eq!(args, ["auth".to_string(), "status".to_string()]);
    assert_eq!(config_dir.as_deref(), Some(Path::new("/tmp/roder-alt")));

    let (args, config_dir) = extract_global_config_dir(&[
        "app-server".to_string(),
        "--config-dir=/tmp/roder-app".to_string(),
        "--listen".to_string(),
        "stdio://".to_string(),
    ])
    .unwrap();

    assert_eq!(
        args,
        [
            "app-server".to_string(),
            "--listen".to_string(),
            "stdio://".to_string()
        ]
    );
    assert_eq!(config_dir.as_deref(), Some(Path::new("/tmp/roder-app")));
}

#[test]
fn parses_runtime_profile_cli_flags() {
    let options =
        parse_cli_options(&["--profile".to_string(), "non-interactive".to_string()]).unwrap();
    assert_eq!(
        options.runtime_profile,
        Some(RuntimeProfile::NonInteractive)
    );

    let options = parse_cli_options(&["--profile=eval".to_string()]).unwrap();
    assert_eq!(options.runtime_profile, Some(RuntimeProfile::Eval));
}

#[test]
fn parses_team_display_cli_flags() {
    let options =
        parse_cli_options(&["--team-display".to_string(), "in-process".to_string()]).unwrap();
    assert_eq!(
        options.team_display,
        Some(roder_api::teams::AgentTeamDisplayMode::InProcess)
    );

    let options = parse_cli_options(&["--team-display=tmux".to_string()]).unwrap();
    assert_eq!(
        options.team_display,
        Some(roder_api::teams::AgentTeamDisplayMode::Tmux)
    );
}

#[test]
fn parses_resume_menu_cli_command() {
    let options = parse_cli_options(&["resume".to_string()]).unwrap();

    assert_eq!(options.startup, TuiStartup::ResumeMenu);
}

#[test]
fn parses_resume_thread_cli_command() {
    let options = parse_cli_options(&[
        "--mode=default".to_string(),
        "resume".to_string(),
        "abc".to_string(),
    ])
    .unwrap();

    assert_eq!(options.policy_mode, Some(PolicyMode::Default));
    assert_eq!(options.startup, TuiStartup::ResumeThread("abc".to_string()));
}

#[test]
fn roadmap_tui_plan_paths_are_normalized() {
    assert_eq!(
        roadmap_tui_plan_path("20-roadmapping-mode.md"),
        "roadmap/20-roadmapping-mode.md"
    );
    assert_eq!(
        roadmap_tui_plan_path("roadmap/20-roadmapping-mode.md"),
        "roadmap/20-roadmapping-mode.md"
    );
    assert_eq!(
        roadmap_tui_plan_path("20-roadmapping-mode"),
        "roadmap/20-roadmapping-mode.md"
    );
}

#[test]
fn decode_response_includes_error_data() {
    let err = decode_response::<serde_json::Value>(JsonRpcResponse {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(1)),
        result: None,
        error: Some(JsonRpcError {
            code: -32000,
            message: "parse failed".to_string(),
            data: Some(serde_json::json!({
                "details": "parse thread metadata /tmp/metadata.json"
            })),
        }),
    })
    .unwrap_err();

    let rendered = err.to_string();
    assert!(rendered.contains("parse failed (-32000)"));
    assert!(rendered.contains("parse thread metadata /tmp/metadata.json"));
}

#[test]
fn policy_mode_defaults_to_bypass() {
    let cfg = roder_config::Config::default();
    assert_eq!(
        resolve_policy_mode(&CliOptions::default(), &cfg).unwrap(),
        PolicyMode::Bypass
    );
}

#[test]
fn config_policy_mode_is_validated() {
    let cfg = roder_config::Config {
        policy_modes: Some(roder_config::PolicyModesConfig {
            default: Some("plna".to_string()),
            ..roder_config::PolicyModesConfig::default()
        }),
        ..roder_config::Config::default()
    };

    let err = resolve_policy_mode(&CliOptions::default(), &cfg).unwrap_err();
    assert!(err.to_string().contains("unsupported policy mode"));
}

#[test]
fn config_runtime_profile_is_validated() {
    let cfg = roder_config::Config {
        runtime_profile: Some("eval".to_string()),
        ..roder_config::Config::default()
    };
    assert_eq!(
        resolve_runtime_profile(&CliOptions::default(), &cfg).unwrap(),
        RuntimeProfile::Eval
    );

    let cfg = roder_config::Config {
        runtime_profile: Some("waiting-room".to_string()),
        ..roder_config::Config::default()
    };
    let err = resolve_runtime_profile(&CliOptions::default(), &cfg).unwrap_err();
    assert!(err.to_string().contains("unsupported runtime profile"));
}
