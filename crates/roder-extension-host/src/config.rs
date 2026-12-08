use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use roder_api::extension::RoderExtension;
use roder_api::notifications::NotificationKind;
use roder_api::policy_mode::PolicyMode;
use roder_api::remote_runner::RunnerDestination;
use roder_ext_github_review::GithubReviewConfig;
#[cfg(feature = "mysql-session")]
use roder_ext_mysql_session::MysqlSessionConfig;
use roder_ext_openai_responses::OpenRouterRouting;
#[cfg(feature = "postgres-session")]
use roder_ext_postgres_session::PostgresSessionConfig;

use crate::subagents::DefaultSubagentsConfig;
use crate::web_search::DefaultWebSearchConfig;

/**
 * API-key inference providers whose registration is declared by the build —
 * the stock CLI derives the set from resolved credentials, a distribution
 * binary pins it via `DistributionOptions` — never by the registry peeking at
 * key presence. A declared provider registers even when its key is absent:
 * `providers/list` reports it unauthenticated and turn-time inference fails
 * with a missing-credential error naming the env var. An undeclared provider
 * stays out of the registry entirely.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferenceProviderSelection {
    Anthropic,
    OpenAi,
    Gemini,
    Vertex,
    Bedrock,
    Xai,
    KimiCode,
}

#[derive(Debug, Clone)]
pub struct DefaultRegistryConfig {
    pub inference_providers: Vec<InferenceProviderSelection>,
    pub openai_api_key: Option<String>,
    pub openai_service_tier: Option<String>,
    pub openai_speech_api_key: Option<String>,
    pub google_speech_access_token: Option<String>,
    pub google_speech_api_key: Option<String>,
    pub google_speech_project_id: Option<String>,
    pub google_speech_location: Option<String>,
    pub anthropic_api_key: Option<String>,
    pub claude_code_cli_path: Option<String>,
    pub claude_code_permission_mode: Option<String>,
    pub claude_code_setting_sources: Option<Vec<String>>,
    pub gemini_api_key: Option<String>,
    pub vertex_credentials_path: Option<String>,
    pub vertex_credentials_json: Option<String>,
    pub vertex_project: Option<String>,
    pub vertex_location: Option<String>,
    pub bedrock_bearer_token: Option<String>,
    pub bedrock_access_key_id: Option<String>,
    pub bedrock_secret_access_key: Option<String>,
    pub bedrock_session_token: Option<String>,
    pub bedrock_profile: Option<String>,
    pub bedrock_region: Option<String>,
    pub bedrock_base_url: Option<String>,
    pub bedrock_force_http1: bool,
    pub xai_api_key: Option<String>,
    pub xai_base_url: Option<String>,
    pub opencode_api_key: Option<String>,
    pub opencode_base_url: Option<String>,
    pub opencode_project_id: Option<String>,
    pub opencode_go_api_key: Option<String>,
    pub opencode_go_base_url: Option<String>,
    pub opencode_go_project_id: Option<String>,
    pub openrouter_api_key: Option<String>,
    pub openrouter_base_url: Option<String>,
    pub openrouter_http_referer: Option<String>,
    pub openrouter_app_title: Option<String>,
    pub openrouter_routing: OpenRouterRouting,
    pub fireworks_api_key: Option<String>,
    pub fireworks_base_url: Option<String>,
    pub roder_cloud_api_key: Option<String>,
    pub roder_cloud_base_url: Option<String>,
    pub roder_cloud_web_url: Option<String>,
    pub cursor_api_key: Option<String>,
    pub cursor_access_token: Option<String>,
    pub cursor_agent_service_url: Option<String>,
    pub cursor_backend_base_url: Option<String>,
    pub kimi_code_api_key: Option<String>,
    pub kimi_code_base_url: Option<String>,
    pub synthetic_api_key: Option<String>,
    pub synthetic_base_url: Option<String>,
    pub deepseek_api_key: Option<String>,
    pub deepseek_base_url: Option<String>,
    pub hopper_api_key: Option<String>,
    pub hopper_base_url: Option<String>,
    pub xiaomi_mimo_api_key: Option<String>,
    pub xiaomi_mimo_base_url: Option<String>,
    pub xiaomi_mimo_token_plan_api_key: Option<String>,
    pub xiaomi_mimo_token_plan_base_url: Option<String>,
    pub custom_inference_providers: Vec<CustomInferenceProviderConfig>,
    pub thread_dir: Option<PathBuf>,
    pub session_store: SessionStoreConfig,
    pub workspace: Option<PathBuf>,
    pub tool_path_scope: roder_tools::ToolPathScope,
    pub command_shell: String,
    pub web_search: Option<DefaultWebSearchConfig>,
    pub subagents: Option<DefaultSubagentsConfig>,
    /// `[zerolang]` settings; used only when the `zerolang` feature is built in.
    pub zerolang: Option<roder_config::ZerolangConfig>,
    /// `[browser_use]` settings; the provider is installed only when enabled.
    /// Its LLM keys come from `openai_api_key` / `anthropic_api_key`.
    pub browser_use: Option<roder_config::BrowserUseConfig>,
    pub cua: Option<roder_config::cua::CuaConfig>,
    pub policy_mode: PolicyMode,
    pub notifications: DefaultNotificationsConfig,
    pub remote_runner_destination: Option<RunnerDestination>,
    pub inference_router: Option<roder_config::InferenceRouterConfig>,
    pub extra_extensions: ExtraExtensions,
    /// Process-hosted extensions from `[[process_extensions]]` config;
    /// enabled entries are installed through `roder-ext-process-host`.
    pub process_extensions: Vec<roder_api::process_extension::ProcessExtensionConfig>,
    /// `[review.publishers.github]` settings for the GitHub review publisher.
    pub github_review: GithubReviewConfig,
    /// Where the extensions this registry installs keep Roder's data:
    /// memory, knowledge (over any `[knowledge].store_path`), the code index
    /// and, without `thread_dir`, threads. `None` is the configured Roder
    /// directory. A host embedding Roder points it at its own folder so the
    /// registry neither reads nor writes the user's own Roder data. It does
    /// not reach an app server's own `index/*` handlers.
    pub data_dir: Option<PathBuf>,
    /// Install the memory extension, including the recall context it adds
    /// to every turn.
    pub memory: bool,
    /// Install the knowledge extension when `[knowledge]` enables it.
    pub knowledge: bool,
    /// Index the workspace and offer code-index context.
    pub code_index: bool,
}

/// Out-of-tree extensions installed after the built-in set. Supplied by
/// distribution binaries that bundle extensions the workspace does not know
/// about; shared handles so one process-level list can feed every registry
/// build.
#[derive(Clone, Default)]
pub struct ExtraExtensions(pub Vec<Arc<dyn RoderExtension>>);

impl std::fmt::Debug for ExtraExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|extension| extension.manifest().id))
            .finish()
    }
}

static DISTRIBUTION_EXTENSIONS: OnceLock<ExtraExtensions> = OnceLock::new();

/// Registers process-wide extra extensions for distribution binaries. Call
/// once before any registry is built; registry-building entry points fold the
/// list into `DefaultRegistryConfig::extra_extensions`.
pub fn set_distribution_extensions(extensions: Vec<Arc<dyn RoderExtension>>) -> anyhow::Result<()> {
    DISTRIBUTION_EXTENSIONS
        .set(ExtraExtensions(extensions))
        .map_err(|_| anyhow::anyhow!("distribution extensions are already set for this process"))
}

pub fn distribution_extensions() -> ExtraExtensions {
    DISTRIBUTION_EXTENSIONS.get().cloned().unwrap_or_default()
}

static DISTRIBUTION_INFERENCE_PROVIDERS: OnceLock<Vec<InferenceProviderSelection>> =
    OnceLock::new();

/**
 * Pins the process-wide API-key inference-provider set for distribution
 * binaries. Call once before any registry is built; callers that derive the
 * declared set from resolved credentials must skip the derivation when this
 * is set.
 */
pub fn set_distribution_inference_providers(
    providers: Vec<InferenceProviderSelection>,
) -> anyhow::Result<()> {
    DISTRIBUTION_INFERENCE_PROVIDERS
        .set(providers)
        .map_err(|_| {
            anyhow::anyhow!("distribution inference providers are already set for this process")
        })
}

pub fn distribution_inference_providers() -> Option<Vec<InferenceProviderSelection>> {
    DISTRIBUTION_INFERENCE_PROVIDERS.get().cloned()
}

impl Default for DefaultRegistryConfig {
    fn default() -> Self {
        Self {
            inference_providers: Vec::new(),
            openai_api_key: None,
            openai_service_tier: None,
            openai_speech_api_key: None,
            google_speech_access_token: None,
            google_speech_api_key: None,
            google_speech_project_id: None,
            google_speech_location: None,
            anthropic_api_key: None,
            claude_code_cli_path: None,
            claude_code_permission_mode: None,
            claude_code_setting_sources: None,
            gemini_api_key: None,
            vertex_credentials_path: None,
            vertex_credentials_json: None,
            vertex_project: None,
            vertex_location: None,
            bedrock_bearer_token: None,
            bedrock_access_key_id: None,
            bedrock_secret_access_key: None,
            bedrock_session_token: None,
            bedrock_profile: None,
            bedrock_region: None,
            bedrock_base_url: None,
            bedrock_force_http1: false,
            xai_api_key: None,
            xai_base_url: None,
            opencode_api_key: None,
            opencode_base_url: None,
            opencode_project_id: None,
            opencode_go_api_key: None,
            opencode_go_base_url: None,
            opencode_go_project_id: None,
            openrouter_api_key: None,
            openrouter_base_url: None,
            openrouter_http_referer: None,
            openrouter_app_title: None,
            openrouter_routing: OpenRouterRouting::default(),
            fireworks_api_key: None,
            fireworks_base_url: None,
            roder_cloud_api_key: None,
            roder_cloud_base_url: None,
            roder_cloud_web_url: None,
            cursor_api_key: None,
            cursor_access_token: None,
            cursor_agent_service_url: None,
            cursor_backend_base_url: None,
            xiaomi_mimo_api_key: None,
            xiaomi_mimo_base_url: None,
            xiaomi_mimo_token_plan_api_key: None,
            xiaomi_mimo_token_plan_base_url: None,
            kimi_code_api_key: None,
            kimi_code_base_url: None,
            synthetic_api_key: None,
            synthetic_base_url: None,
            deepseek_api_key: None,
            deepseek_base_url: None,
            hopper_api_key: None,
            hopper_base_url: None,
            custom_inference_providers: Vec::new(),
            thread_dir: None,
            session_store: SessionStoreConfig::Jsonl,
            workspace: None,
            tool_path_scope: roder_tools::ToolPathScope::default(),
            command_shell: roder_api::command_shell::default_command_shell(),
            web_search: None,
            subagents: None,
            zerolang: None,
            browser_use: None,
            cua: None,
            policy_mode: PolicyMode::Default,
            notifications: DefaultNotificationsConfig::default(),
            remote_runner_destination: None,
            inference_router: None,
            extra_extensions: ExtraExtensions::default(),
            process_extensions: Vec::new(),
            github_review: GithubReviewConfig::default(),
            data_dir: None,
            memory: true,
            knowledge: true,
            code_index: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SessionStoreConfig {
    #[default]
    Jsonl,
    #[cfg(feature = "postgres-session")]
    Postgres(PostgresSessionConfig),
    #[cfg(feature = "mysql-session")]
    Mysql(MysqlSessionConfig),
    /// Bind persistence to a previously acquired durable runtime generation.
    #[cfg(feature = "mysql-session")]
    MysqlOwned {
        config: MysqlSessionConfig,
        owner: roder_ext_mysql_session::ownership::RuntimeOwnerLease,
    },
}

#[derive(Debug, Clone)]
pub struct DefaultNotificationsConfig {
    pub enabled: bool,
    pub terminal: bool,
    pub desktop: bool,
    pub enabled_kinds: Vec<NotificationKind>,
}

impl Default for DefaultNotificationsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            terminal: true,
            desktop: true,
            enabled_kinds: vec![
                NotificationKind::NeedsInput,
                NotificationKind::TurnIdle,
                NotificationKind::TaskCompleted,
                NotificationKind::TaskFailed,
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub struct CustomInferenceProviderConfig {
    pub id: String,
    pub name: Option<String>,
    pub api_key: Option<String>,
    pub base_url: String,
    pub protocol: roder_config::CustomProviderProtocol,
    pub models: Vec<String>,
    pub context_window: Option<u32>,
    pub tool_allowlist: Vec<String>,
    pub capabilities: roder_api::provider_capabilities::ResponsesProviderCapabilities,
}

#[cfg(any(feature = "embeddings", feature = "images", feature = "honcho"))]
pub(crate) fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}
