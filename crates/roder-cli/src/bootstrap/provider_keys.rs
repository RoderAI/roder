use roder_api::catalog::{
    PROVIDER_BEDROCK, PROVIDER_CLAUDE_CODE, PROVIDER_DEEPSEEK, PROVIDER_FIREWORKS, PROVIDER_HOPPER,
    PROVIDER_KIMI_CODE, PROVIDER_OPENAI, PROVIDER_OPENROUTER, PROVIDER_RODER_CLOUD,
    PROVIDER_SYNTHETIC, PROVIDER_XIAOMI_MIMO, PROVIDER_XIAOMI_MIMO_TOKEN_PLAN,
};

use crate::bootstrap::env_nonempty;

pub(crate) struct ProviderKeys {
    pub(crate) openai: Option<String>,
    pub(crate) openai_speech: Option<String>,
    pub(crate) google_speech_access_token: Option<String>,
    pub(crate) google_speech_api_key: Option<String>,
    pub(crate) google_speech_project_id: Option<String>,
    pub(crate) google_speech_location: Option<String>,
    pub(crate) anthropic: Option<String>,
    pub(crate) claude_code_cli_path: Option<String>,
    pub(crate) claude_code_permission_mode: Option<String>,
    pub(crate) claude_code_setting_sources: Option<Vec<String>>,
    pub(crate) gemini: Option<String>,
    pub(crate) vertex_credentials_path: Option<String>,
    pub(crate) vertex_credentials_json: Option<String>,
    pub(crate) vertex_project: Option<String>,
    pub(crate) vertex_location: Option<String>,
    pub(crate) bedrock_bearer_token: Option<String>,
    pub(crate) bedrock_access_key_id: Option<String>,
    pub(crate) bedrock_secret_access_key: Option<String>,
    pub(crate) bedrock_session_token: Option<String>,
    pub(crate) bedrock_profile: Option<String>,
    pub(crate) bedrock_region: Option<String>,
    pub(crate) bedrock_base_url: Option<String>,
    pub(crate) bedrock_force_http1: bool,
    pub(crate) xai: Option<String>,
    pub(crate) xai_base_url: Option<String>,
    pub(crate) opencode: Option<String>,
    pub(crate) opencode_base_url: Option<String>,
    pub(crate) opencode_project_id: Option<String>,
    pub(crate) opencode_go: Option<String>,
    pub(crate) opencode_go_base_url: Option<String>,
    pub(crate) opencode_go_project_id: Option<String>,
    pub(crate) openrouter: Option<String>,
    pub(crate) openrouter_base_url: Option<String>,
    pub(crate) openrouter_http_referer: Option<String>,
    pub(crate) openrouter_app_title: Option<String>,
    pub(crate) openrouter_routing: roder_ext_openai_responses::OpenRouterRouting,
    pub(crate) openai_service_tier: Option<String>,
    pub(crate) fireworks: Option<String>,
    pub(crate) fireworks_base_url: Option<String>,
    pub(crate) roder_cloud: Option<String>,
    pub(crate) roder_cloud_base_url: Option<String>,
    pub(crate) roder_cloud_web_url: Option<String>,
    pub(crate) cursor: Option<String>,
    pub(crate) cursor_access_token: Option<String>,
    pub(crate) cursor_agent_service_url: Option<String>,
    pub(crate) cursor_backend_base_url: Option<String>,
    pub(crate) xiaomi_mimo: Option<String>,
    pub(crate) xiaomi_mimo_base_url: Option<String>,
    pub(crate) xiaomi_mimo_token_plan: Option<String>,
    pub(crate) xiaomi_mimo_token_plan_base_url: Option<String>,
    pub(crate) kimi_code: Option<String>,
    pub(crate) kimi_code_base_url: Option<String>,
    pub(crate) synthetic: Option<String>,
    pub(crate) synthetic_base_url: Option<String>,
    pub(crate) deepseek: Option<String>,
    pub(crate) deepseek_base_url: Option<String>,
    pub(crate) hopper: Option<String>,
    pub(crate) hopper_base_url: Option<String>,
}

fn first_env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| std::env::var(name).ok())
}

fn provider_api_key(
    cfg: &roder_config::Config,
    provider_id: &str,
    env_names: &[&str],
) -> Option<String> {
    first_env(env_names)
        .or_else(|| {
            cfg.providers
                .get(provider_id)
                .and_then(|p| p.api_key.clone())
        })
        .or_else(|| {
            cfg.providers
                .get(provider_id)
                .and_then(|p| p.api_key_env.as_deref())
                .and_then(env_nonempty)
        })
}

fn provider_base_url(
    cfg: &roder_config::Config,
    provider_id: &str,
    env_names: &[&str],
) -> Option<String> {
    cfg.providers
        .get(provider_id)
        .and_then(|p| p.base_url.clone())
        .or_else(|| first_env(env_names))
}

fn provider_project_id(
    cfg: &roder_config::Config,
    provider_id: &str,
    env_names: &[&str],
) -> Option<String> {
    first_env(env_names)
        .or_else(|| {
            cfg.providers
                .get(provider_id)
                .and_then(|p| p.project_id.clone())
        })
        .or_else(|| {
            cfg.providers
                .get(provider_id)
                .and_then(|p| p.project_id_env.as_deref())
                .and_then(env_nonempty)
        })
}

pub(crate) fn provider_keys(cfg: &roder_config::Config) -> ProviderKeys {
    let claude = cfg.providers.get(PROVIDER_CLAUDE_CODE);
    let bedrock_cfg = cfg.providers.get(PROVIDER_BEDROCK);
    let openrouter_cfg = cfg.providers.get(PROVIDER_OPENROUTER);
    ProviderKeys {
        openai: first_env(&["OPENAI_API_KEY"])
            .or_else(|| cfg.providers.get("openai").and_then(|p| p.api_key.clone()))
            .or_else(|| {
                cfg.providers
                    .get("openai_responses")
                    .and_then(|p| p.api_key.clone())
            }),
        openai_speech: provider_api_key(
            cfg,
            "openai-speech",
            &["RODER_OPENAI_SPEECH_API_KEY", "OPENAI_API_KEY"],
        ),
        google_speech_access_token: first_env(&["RODER_GOOGLE_SPEECH_ACCESS_TOKEN"]),
        google_speech_api_key: provider_api_key(
            cfg,
            "google-speech",
            &[
                "RODER_GOOGLE_SPEECH_API_KEY",
                "GEMINI_API_TOKEN",
                "GEMINI_API_KEY",
                "GOOGLE_API_KEY",
            ],
        ),
        google_speech_project_id: provider_project_id(
            cfg,
            "google-speech",
            &["RODER_GOOGLE_SPEECH_PROJECT", "GOOGLE_CLOUD_PROJECT"],
        ),
        google_speech_location: first_env(&["RODER_GOOGLE_SPEECH_LOCATION"]),
        anthropic: first_env(&["ANTHROPIC_API_KEY"]).or_else(|| {
            cfg.providers
                .get("anthropic")
                .and_then(|p| p.api_key.clone())
        }),
        claude_code_cli_path: claude
            .and_then(|p| p.cli_path.clone())
            .or_else(|| first_env(&["RODER_CLAUDE_CODE_CLI_PATH", "CLAUDE_CODE_CLI_PATH"])),
        claude_code_permission_mode: claude.and_then(|p| p.permission_mode.clone()).or_else(|| {
            first_env(&[
                "RODER_CLAUDE_CODE_PERMISSION_MODE",
                "CLAUDE_CODE_PERMISSION_MODE",
            ])
        }),
        claude_code_setting_sources: claude.and_then(|p| p.setting_sources.clone()),
        gemini: first_env(&[
            "GEMINI_API_TOKEN",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_GENAI_API_KEY",
            "GOOGLE_AI_API_KEY",
        ])
        .or_else(|| cfg.providers.get("gemini").and_then(|p| p.api_key.clone())),
        vertex_credentials_path: first_env(&["GOOGLE_APPLICATION_CREDENTIALS"]),
        vertex_credentials_json: first_env(&["VERTEX_CREDENTIALS_JSON"]),
        vertex_project: provider_project_id(cfg, "vertex", &["VERTEX_PROJECT"]),
        vertex_location: first_env(&["VERTEX_LOCATION"]),
        bedrock_bearer_token: provider_api_key(
            cfg,
            PROVIDER_BEDROCK,
            &["AWS_BEARER_TOKEN_BEDROCK"],
        ),
        bedrock_access_key_id: first_env(&["AWS_ACCESS_KEY_ID"]),
        bedrock_secret_access_key: first_env(&["AWS_SECRET_ACCESS_KEY"]),
        bedrock_session_token: first_env(&["AWS_SESSION_TOKEN"]),
        bedrock_profile: first_env(&["AWS_PROFILE"])
            .or_else(|| bedrock_cfg.and_then(|p| p.profile.clone())),
        bedrock_region: first_env(&["AWS_REGION", "AWS_DEFAULT_REGION"])
            .or_else(|| bedrock_cfg.and_then(|p| p.region.clone())),
        bedrock_base_url: provider_base_url(
            cfg,
            PROVIDER_BEDROCK,
            &["BEDROCK_BASE_URL", "RODER_BEDROCK_BASE_URL"],
        ),
        bedrock_force_http1: first_env(&["AWS_BEDROCK_FORCE_HTTP1"]).as_deref() == Some("1"),
        xai: first_env(&["XAI_API_KEY", "RODER_XAI_API_KEY"])
            .or_else(|| cfg.providers.get("xai").and_then(|p| p.api_key.clone())),
        xai_base_url: first_env(&["RODER_XAI_BASE_URL", "XAI_BASE_URL"]),
        opencode: provider_api_key(
            cfg,
            "opencode",
            &[
                "OPENCODE_API_KEY",
                "OPENCODE_ZEN_API_KEY",
                "RODER_OPENCODE_API_KEY",
            ],
        ),
        opencode_base_url: provider_base_url(
            cfg,
            "opencode",
            &[
                "RODER_OPENCODE_BASE_URL",
                "OPENCODE_BASE_URL",
                "OPENCODE_ZEN_BASE_URL",
            ],
        ),
        opencode_project_id: provider_project_id(cfg, "opencode", &[]),
        opencode_go: provider_api_key(
            cfg,
            "opencode-go",
            &[
                "OPENCODE_GO_API_KEY",
                "RODER_OPENCODE_GO_API_KEY",
                "OPENCODE_API_KEY",
            ],
        ),
        opencode_go_base_url: provider_base_url(
            cfg,
            "opencode-go",
            &["RODER_OPENCODE_GO_BASE_URL", "OPENCODE_GO_BASE_URL"],
        ),
        opencode_go_project_id: provider_project_id(cfg, "opencode-go", &[]),
        openrouter: provider_api_key(
            cfg,
            PROVIDER_OPENROUTER,
            &["OPENROUTER_API_KEY", "RODER_OPENROUTER_API_KEY"],
        ),
        openrouter_base_url: provider_base_url(
            cfg,
            PROVIDER_OPENROUTER,
            &["RODER_OPENROUTER_BASE_URL", "OPENROUTER_BASE_URL"],
        ),
        openrouter_http_referer: openrouter_cfg
            .and_then(|p| p.http_referer.clone())
            .or_else(|| first_env(&["RODER_OPENROUTER_HTTP_REFERER", "OPENROUTER_HTTP_REFERER"])),
        openrouter_app_title: openrouter_cfg
            .and_then(|p| p.app_title.clone())
            .or_else(|| first_env(&["RODER_OPENROUTER_APP_TITLE", "OPENROUTER_APP_TITLE"])),
        openai_service_tier: cfg
            .providers
            .get(PROVIDER_OPENAI)
            .and_then(|p| p.service_tier.clone()),
        openrouter_routing: openrouter_cfg
            .map(|p| {
                roder_ext_openai_responses::OpenRouterRouting::from_config(
                    p.routing.clone(),
                    p.model_routing.clone(),
                    p.service_tier.clone(),
                )
            })
            .unwrap_or_default(),
        fireworks: provider_api_key(
            cfg,
            PROVIDER_FIREWORKS,
            &["FIREWORKS_API_KEY", "RODER_FIREWORKS_API_KEY"],
        ),
        fireworks_base_url: provider_base_url(
            cfg,
            PROVIDER_FIREWORKS,
            &[
                "RODER_FIREWORKS_BASE_URL",
                "FIREWORKS_API_BASE_URL",
                "FIREWORKS_BASE_URL",
            ],
        ),
        roder_cloud: provider_api_key(
            cfg,
            PROVIDER_RODER_CLOUD,
            &["RODER_CLOUD_API_KEY", "RODER_CLOUD_TOKEN"],
        ),
        roder_cloud_base_url: provider_base_url(
            cfg,
            PROVIDER_RODER_CLOUD,
            &["RODER_CLOUD_BASE_URL"],
        ),
        roder_cloud_web_url: first_env(&["RODER_CLOUD_WEB_URL"]),
        cursor: provider_api_key(cfg, "cursor", &["CURSOR_API_KEY", "RODER_CURSOR_API_KEY"]),
        cursor_access_token: first_env(&["CURSOR_ACCESS_TOKEN", "CURSOR_AUTH_TOKEN"]),
        cursor_agent_service_url: provider_base_url(
            cfg,
            "cursor",
            &["RODER_CURSOR_AGENT_SERVICE_URL", "CURSOR_AGENT_SERVICE_URL"],
        ),
        cursor_backend_base_url: first_env(&[
            "RODER_CURSOR_BACKEND_BASE_URL",
            "CURSOR_BACKEND_BASE_URL",
        ]),
        xiaomi_mimo: provider_api_key(
            cfg,
            PROVIDER_XIAOMI_MIMO,
            &[
                "MIMO_API_KEY",
                "XIAOMI_MIMO_API_KEY",
                "RODER_XIAOMI_MIMO_API_KEY",
            ],
        ),
        xiaomi_mimo_base_url: provider_base_url(
            cfg,
            PROVIDER_XIAOMI_MIMO,
            &[
                "MIMO_BASE_URL",
                "XIAOMI_MIMO_BASE_URL",
                "RODER_XIAOMI_MIMO_BASE_URL",
            ],
        ),
        xiaomi_mimo_token_plan: provider_api_key(
            cfg,
            PROVIDER_XIAOMI_MIMO_TOKEN_PLAN,
            &[
                "MIMO_TOKEN_PLAN_API_KEY",
                "XIAOMI_MIMO_TOKEN_PLAN_API_KEY",
                "RODER_XIAOMI_MIMO_TOKEN_PLAN_API_KEY",
            ],
        ),
        xiaomi_mimo_token_plan_base_url: provider_base_url(
            cfg,
            PROVIDER_XIAOMI_MIMO_TOKEN_PLAN,
            &[
                "MIMO_TOKEN_PLAN_BASE_URL",
                "XIAOMI_MIMO_TOKEN_PLAN_BASE_URL",
                "RODER_XIAOMI_MIMO_TOKEN_PLAN_BASE_URL",
            ],
        ),
        kimi_code: provider_api_key(
            cfg,
            PROVIDER_KIMI_CODE,
            &["KIMI_CODE_API_KEY", "RODER_KIMI_CODE_API_KEY"],
        ),
        kimi_code_base_url: provider_base_url(
            cfg,
            PROVIDER_KIMI_CODE,
            &["RODER_KIMI_CODE_BASE_URL", "KIMI_CODE_BASE_URL"],
        ),
        synthetic: provider_api_key(
            cfg,
            PROVIDER_SYNTHETIC,
            &["SYNTHETIC_API_KEY", "RODER_SYNTHETIC_API_KEY"],
        ),
        synthetic_base_url: provider_base_url(
            cfg,
            PROVIDER_SYNTHETIC,
            &["RODER_SYNTHETIC_BASE_URL", "SYNTHETIC_BASE_URL"],
        ),
        deepseek: provider_api_key(
            cfg,
            PROVIDER_DEEPSEEK,
            &["DEEPSEEK_API_KEY", "RODER_DEEPSEEK_API_KEY"],
        ),
        deepseek_base_url: provider_base_url(
            cfg,
            PROVIDER_DEEPSEEK,
            &["RODER_DEEPSEEK_BASE_URL", "DEEPSEEK_BASE_URL"],
        ),
        hopper: provider_api_key(
            cfg,
            PROVIDER_HOPPER,
            &["HOPPER_API_KEY", "RODER_HOPPER_API_KEY"],
        ),
        hopper_base_url: resolve_hopper_base_url(
            cfg.providers
                .get(PROVIDER_HOPPER)
                .and_then(|p| p.base_url.clone()),
            env_nonempty,
        ),
    }
}

pub(crate) fn resolve_hopper_base_url(
    configured: Option<String>,
    mut env: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    configured
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env("HOPPER_BASE_URL"))
        .or_else(|| env("RODER_HOPPER_BASE_URL"))
}
