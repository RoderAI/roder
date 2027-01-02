pub(crate) mod auto_and_mcp;
pub(crate) mod provider_keys;
pub(crate) mod providers;
pub(crate) mod runtime_config;
pub(crate) mod tools_and_runners;

use std::path::PathBuf;
use std::sync::Arc;

use roder_api::catalog::{DEFAULT_MODEL_ID, MODEL_AUTO, PROVIDER_AUTO, PROVIDER_MOCK};
use roder_api::policy_mode::PolicyMode;
use roder_core::model_profiles::resolve_model_profiles;
use roder_core::{Runtime, RuntimeConfig};
use roder_extension_host::{
    DefaultRegistryConfig, build_default_registry, distribution_extensions,
    distribution_inference_providers,
};

use crate::args::CliOptions;
use crate::discovery;
use crate::inference_provider_selection::stock_inference_providers;
use crate::packages;
use crate::stats;

use provider_keys::provider_keys;
use providers::{
    custom_inference_providers, repair_unregistered_default_provider, resolve_provider_model,
    select_initial_auto_baseline, unavailable_provider_reason,
};
use runtime_config::{
    model_profile_overrides_from_config, resolve_dynamic_workflows_config,
    resolve_inference_router_config, resolve_media_generation_config, resolve_model_edit_tools,
    resolve_model_parallel_tool_calls, resolve_notifications_config, resolve_policy_mode,
    resolve_reliability_config, resolve_review_config, resolve_runtime_profile,
    resolve_speed_policy_config, resolve_subagents_config,
};
use tools_and_runners::{
    resolve_browser_use_config, resolve_command_shell, resolve_model_tool_search_configs,
    resolve_provider_tool_search_configs, resolve_remote_runner_destination,
    resolve_session_store_config, resolve_tool_allowlist, resolve_tool_path_scope,
    resolve_tool_search_config,
};

pub(crate) async fn build_runtime_from_config(
    options: CliOptions,
) -> anyhow::Result<(Arc<Runtime>, String)> {
    build_runtime_with_config(options, roder_config::load_config()?).await
}

pub(crate) async fn build_runtime_with_config(
    options: CliOptions,
    cfg: roder_config::Config,
) -> anyhow::Result<(Arc<Runtime>, String)> {
    let config_dir = roder_config::config_dir();
    let keys = provider_keys(&cfg);
    let web_search = roder_extension_host::resolve_web_search_config(cfg.web_search.as_ref())?;
    let policy_mode = resolve_policy_mode(&options, &cfg)?;
    let runtime_profile = resolve_runtime_profile(&options, &cfg)?;
    let speed_policy = resolve_speed_policy_config(cfg.speed_policy.as_ref());
    let dynamic_workflows =
        resolve_dynamic_workflows_config(cfg.dynamic_workflows.as_ref(), options.one_shot);
    let reliability = resolve_reliability_config(cfg.reliability.as_ref(), runtime_profile);
    let custom_inference_provider_configs = custom_inference_providers(&cfg);
    let skills_config = cfg.skills.clone();
    let (mut default_provider, mut configured_model) =
        if let Some(model_ref) = options.model_ref.as_ref().filter(|r| r.is_roder()) {
            (model_ref.provider.clone(), Some(model_ref.model_id.clone()))
        } else if let Some(model_ref) = cfg.default_model_ref()?.filter(|r| r.is_roder()) {
            (model_ref.provider, Some(model_ref.model_id))
        } else {
            resolve_provider_model(cfg.provider, cfg.model)
        };
    let auto_mode_requested = default_provider == PROVIDER_AUTO
        || configured_model
            .as_deref()
            .is_some_and(|model| model.eq_ignore_ascii_case(MODEL_AUTO));
    let (auto_baseline_provider, auto_baseline_model) =
        select_initial_auto_baseline(&keys, &custom_inference_provider_configs);
    if auto_mode_requested {
        default_provider = auto_baseline_provider.clone();
        configured_model = Some(auto_baseline_model.clone());
    }
    if let Some(repair) = repair_unregistered_default_provider(
        &default_provider,
        &keys,
        &custom_inference_provider_configs,
    ) {
        if options.one_shot
            && options.model_for_this_run
            && let Some(model_ref) = &options.model_ref
        {
            anyhow::bail!(
                "cannot use --model {model_ref}: {}",
                unavailable_provider_reason(&default_provider)
            );
        }
        let original_provider = std::mem::replace(&mut default_provider, repair.provider);
        configured_model = Some(repair.model);
        eprintln!(
            "warning: default provider {original_provider:?} is not registered; using {:?}",
            default_provider
        );
        if repair.persist
            && !options.one_shot
            && !options.model_for_this_run
            && let Err(err) = roder_config::save_default_model_ref(&roder_api::ModelRef::roder(
                &default_provider,
                configured_model.as_deref().unwrap_or(DEFAULT_MODEL_ID),
            ))
        {
            eprintln!("warning: failed to repair default provider in config.toml: {err}");
        }
    }
    let default_model = configured_model.clone().unwrap_or_else(|| {
        if default_provider == PROVIDER_MOCK {
            "mock".to_string()
        } else {
            DEFAULT_MODEL_ID.to_string()
        }
    });
    let (router_baseline_provider, router_baseline_model) = if auto_mode_requested {
        (default_provider.as_str(), default_model.as_str())
    } else {
        (
            auto_baseline_provider.as_str(),
            auto_baseline_model.as_str(),
        )
    };
    let effective_inference_router_cfg = auto_and_mcp::resolve_effective_inference_router_config(
        cfg.inference_router.as_ref(),
        auto_mode_requested,
        router_baseline_provider,
        router_baseline_model,
    );
    let inference_router =
        resolve_inference_router_config(effective_inference_router_cfg.as_ref())?;
    let agent_swarm_config = roder_config::resolve_agent_swarm_config(cfg.agent_swarm.as_ref());
    let subagents = resolve_subagents_config(
        cfg.subagents.as_ref(),
        default_provider.clone(),
        default_model.clone(),
        agent_swarm_config,
    )
    .await?;
    let model_edit_tools = resolve_model_edit_tools(&cfg.models)?;
    let model_parallel_tool_calls = resolve_model_parallel_tool_calls(&cfg.models);
    let model_profiles =
        resolve_model_profiles(&model_profile_overrides_from_config(&cfg.model_profiles))?;
    let notifications = resolve_notifications_config(cfg.notifications.as_ref())?;
    let remote_runner_destination = resolve_remote_runner_destination(cfg.remote_runners.as_ref())?;
    let session_store = resolve_session_store_config(cfg.sessions.as_ref())?;
    let tool_path_scope = resolve_tool_path_scope(cfg.tools.as_ref())?;
    let command_shell = resolve_command_shell(cfg.tools.as_ref());
    let tool_allowlist = resolve_tool_allowlist(cfg.tools.as_ref());
    let browser_use = resolve_browser_use_config(cfg.browser_use.as_ref(), options.browser_use);
    let search_index_enabled = cfg
        .search_index
        .as_ref()
        .map(|search_index| search_index.enabled)
        .unwrap_or(true);
    roder_search::set_search_index_enabled(search_index_enabled);
    if policy_mode == PolicyMode::Bypass
        && cfg
            .policy_modes
            .as_ref()
            .and_then(|policy| policy.warn_on_bypass)
            .unwrap_or(false)
    {
        eprintln!("warning: bypass policy mode is active; tool approvals are auto-approved");
    }

    let workspace = std::env::current_dir().ok();
    let tool_search = resolve_tool_search_config(cfg.tool_search.as_ref());
    let provider_tool_search = resolve_provider_tool_search_configs(&cfg.providers);
    let model_tool_search = resolve_model_tool_search_configs(&cfg.models);
    let mut extra_extensions =
        stats::extensions_with_usage_analytics(distribution_extensions(), cfg.analytics.clone());
    if let Some(mcp_ext) =
        auto_and_mcp::mcp_extension(&extra_extensions, workspace.clone(), options.mcp_start).await
    {
        extra_extensions.0.push(mcp_ext);
    }
    if let Some(store_path) = &options.thread_automations
        && let Some(project) = &workspace
    {
        extra_extensions
            .0
            .push(Arc::new(roder_automations::thread::ThreadAutomations {
                store_path: store_path.clone(),
                project: project.clone(),
            }));
    }
    let inference_providers =
        distribution_inference_providers().unwrap_or_else(|| stock_inference_providers(&keys));
    let custom_chat_providers = custom_inference_provider_configs
        .iter()
        .filter(|provider| {
            provider.protocol == roder_config::CustomProviderProtocol::ChatCompletions
        })
        .map(|provider| {
            (
                provider.id.clone(),
                roder_core::runtime::CustomChatProviderBudget {
                    context_window: provider.context_window,
                    tool_allowlist: provider.tool_allowlist.clone(),
                },
            )
        })
        .collect();
    let registry = build_default_registry(DefaultRegistryConfig {
        inference_providers,
        openai_api_key: keys.openai,
        openai_service_tier: keys.openai_service_tier,
        openai_speech_api_key: keys.openai_speech,
        google_speech_access_token: keys.google_speech_access_token,
        google_speech_api_key: keys.google_speech_api_key,
        google_speech_project_id: keys.google_speech_project_id,
        google_speech_location: keys.google_speech_location,
        anthropic_api_key: keys.anthropic,
        claude_code_cli_path: keys.claude_code_cli_path,
        claude_code_permission_mode: keys.claude_code_permission_mode,
        claude_code_setting_sources: keys.claude_code_setting_sources,
        gemini_api_key: keys.gemini,
        vertex_credentials_path: keys.vertex_credentials_path,
        vertex_credentials_json: keys.vertex_credentials_json,
        vertex_project: keys.vertex_project,
        vertex_location: keys.vertex_location,
        bedrock_bearer_token: keys.bedrock_bearer_token,
        bedrock_access_key_id: keys.bedrock_access_key_id,
        bedrock_secret_access_key: keys.bedrock_secret_access_key,
        bedrock_session_token: keys.bedrock_session_token,
        bedrock_profile: keys.bedrock_profile,
        bedrock_region: keys.bedrock_region,
        bedrock_base_url: keys.bedrock_base_url,
        bedrock_force_http1: keys.bedrock_force_http1,
        xai_api_key: keys.xai,
        xai_base_url: keys.xai_base_url,
        opencode_api_key: keys.opencode,
        opencode_base_url: keys.opencode_base_url,
        opencode_project_id: keys.opencode_project_id,
        opencode_go_api_key: keys.opencode_go,
        opencode_go_base_url: keys.opencode_go_base_url,
        opencode_go_project_id: keys.opencode_go_project_id,
        openrouter_api_key: keys.openrouter,
        openrouter_base_url: keys.openrouter_base_url,
        openrouter_http_referer: keys.openrouter_http_referer,
        openrouter_app_title: keys.openrouter_app_title,
        openrouter_routing: keys.openrouter_routing,
        fireworks_api_key: keys.fireworks,
        fireworks_base_url: keys.fireworks_base_url,
        roder_cloud_api_key: keys.roder_cloud,
        roder_cloud_base_url: keys.roder_cloud_base_url,
        roder_cloud_web_url: keys.roder_cloud_web_url,
        cursor_api_key: keys.cursor,
        cursor_access_token: keys.cursor_access_token,
        cursor_agent_service_url: keys.cursor_agent_service_url,
        cursor_backend_base_url: keys.cursor_backend_base_url,
        xiaomi_mimo_api_key: keys.xiaomi_mimo,
        xiaomi_mimo_base_url: keys.xiaomi_mimo_base_url,
        xiaomi_mimo_token_plan_api_key: keys.xiaomi_mimo_token_plan,
        xiaomi_mimo_token_plan_base_url: keys.xiaomi_mimo_token_plan_base_url,
        kimi_code_api_key: keys.kimi_code,
        kimi_code_base_url: keys.kimi_code_base_url,
        synthetic_api_key: keys.synthetic,
        synthetic_base_url: keys.synthetic_base_url,
        deepseek_api_key: keys.deepseek,
        deepseek_base_url: keys.deepseek_base_url,
        hopper_api_key: keys.hopper,
        hopper_base_url: keys.hopper_base_url,
        custom_inference_providers: custom_inference_provider_configs,
        thread_dir: None,
        session_store,
        workspace: workspace.clone(),
        tool_path_scope,
        command_shell: command_shell.clone(),
        web_search: web_search.external,
        subagents,
        browser_use,
        cua: cfg.cua.clone(),
        policy_mode,
        notifications,
        remote_runner_destination: remote_runner_destination.clone(),
        inference_router: effective_inference_router_cfg,
        extra_extensions,
        github_review: roder_extension_host::github_review_config(cfg.review.as_ref())?,
        process_extensions: packages::merged_process_extensions(
            cfg.process_extensions.clone(),
            workspace.as_deref(),
        ),
        data_dir: None,
        memory: true,
        knowledge: true,
        code_index: true,
    })?;

    let runtime = Arc::new(Runtime::new(
        registry,
        RuntimeConfig {
            default_provider: default_provider.clone(),
            default_model: default_model.clone(),
            reasoning: cfg.reasoning,
            verbosity: options.verbosity.clone(),
            model_context_window: cfg.model_context_window,
            model_auto_compact_token_limits: cfg
                .model_profiles
                .iter()
                .filter_map(|(model, profile)| {
                    profile
                        .auto_compact_token_limit
                        .map(|limit| (model.clone(), limit))
                })
                .collect(),
            auto_compact_token_limit: cfg.auto_compact_token_limit,
            custom_chat_providers,
            file_backed_dynamic_context: cfg
                .context
                .as_ref()
                .map(|context| context.file_backed_dynamic_context)
                .unwrap_or(true),
            hosted_web_search: web_search.hosted,
            tool_search,
            provider_tool_search,
            model_tool_search,
            model_edit_tools,
            model_parallel_tool_calls,
            model_profiles,
            tool_allowlist,
            external_tool_timeout_seconds: external_tool_timeout_seconds()?,
            command_shell,
            workspace: workspace.map(|p| p.display().to_string()),
            policy_mode,
            agent_swarm_mode: false,
            ultra_mode: false,
            runtime_profile,
            inference_router,
            speed_policy,
            dynamic_workflows,
            reliability,
            turn_deadline_seconds: cfg
                .speed_policy
                .as_ref()
                .and_then(|speed| speed.eval_deadline_seconds),
            remote_runner_destination,
            team_data_dir: Some(config_dir.join("teams")),
            roadmap_data_dir: Some(config_dir.clone()),
            media_generation: resolve_media_generation_config(cfg.media.as_ref()),
            review: resolve_review_config(cfg.review.as_ref()),
        },
    )?);
    let skills_registry = roder_config::build_skills_registry(
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        skills_config.as_ref(),
    );
    runtime.set_skills(skills_registry).await;
    if let Err(error) = discovery::initialize(&runtime).await {
        eprintln!("warning: discovery catalog unavailable: {error:#}");
    }

    let startup_model = if auto_mode_requested {
        MODEL_AUTO.to_string()
    } else {
        default_model
    };
    Ok((runtime, startup_model))
}

/**
 * Host override for how long external tool calls wait on `tools/resolve`.
 * Unparseable values fail startup instead of silently running with the
 * 300s default the host believed it had overridden.
 */
fn external_tool_timeout_seconds() -> anyhow::Result<u64> {
    let Some(value) = env_nonempty("RODER_EXTERNAL_TOOL_TIMEOUT_SECONDS") else {
        return Ok(roder_core::DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS);
    };
    value.parse().map_err(|err| {
        anyhow::anyhow!(
            "RODER_EXTERNAL_TOOL_TIMEOUT_SECONDS must be a whole number of seconds, got {value:?}: {err}"
        )
    })
}

pub(crate) fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .and_then(|value| trim_nonempty(Some(value)))
}

pub(crate) fn trim_nonempty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
