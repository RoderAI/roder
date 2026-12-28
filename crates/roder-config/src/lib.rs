use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub mod agent_node;
pub mod analytics;
mod context_window;
pub mod cua;
pub mod dynamic_workflows;
pub mod hosted;
pub mod loader;
pub mod marketplaces;
pub mod overlay;
pub mod packages;
#[cfg(test)]
mod provider_capabilities_tests;
pub mod providers;
pub mod runtime;
pub mod search;
pub mod storage;
#[cfg(test)]
mod tests;
pub mod tools;
pub mod validation;
pub mod workflow_import;

pub use context_window::*;
pub use dynamic_workflows::{DynamicWorkflowApprovalConfig, DynamicWorkflowsConfig};
pub use loader::{
    RODER_CONFIG_DIR_ENV, RODER_DATA_DIR_ENV, build_skills_registry, config_dir, config_file_path,
    delete_provider_api_key, delete_provider_api_key_to_path, load_config, provider_api_key,
    save_default_image_model, save_default_image_model_to_path, save_default_model_ref,
    save_default_model_ref_reasoning, save_default_model_ref_reasoning_to_path,
    save_default_model_ref_to_path, save_default_policy_mode, save_default_policy_mode_to_path,
    save_default_provider_model, save_default_provider_model_reasoning,
    save_default_provider_model_reasoning_to_path, save_default_provider_model_to_path,
    save_file_backed_dynamic_context, save_file_backed_dynamic_context_to_path,
    save_memory_embedding_provider, save_memory_embedding_provider_to_path, save_provider_api_key,
    save_provider_api_key_to_path, save_search_index_enabled, save_search_index_enabled_to_path,
    save_skills_config, save_skills_config_to_path, save_tools_shell, save_tools_shell_to_path,
};
pub use marketplaces::*;
pub use overlay::ConfigOverlay;
pub use providers::{
    CustomProviderProtocol, EmbeddingProviderConfig, InferenceRouterConfig, ModelConfig,
    ModelHarnessProfileConfig, ModelProfileReasoningConfig, ProviderConfig, ToolSearchConfig,
};
pub use runtime::{
    AgentSwarmConfig, AgentTeamsConfig, AgentTeamsSplitPaneConfig, ContextConfig,
    DEFAULT_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS,
    DEFAULT_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS, DEFAULT_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS,
    DEFAULT_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS, LifecycleConfig,
    MAX_LIFECYCLE_COMPLETED_PROCESS_DIAGNOSTICS, MAX_LIFECYCLE_PROCESS_TIMEOUT_MS,
    MAX_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS, RODER_AGENT_SWARM_CHILD_TIMEOUT_SECONDS_ENV,
    RODER_AGENT_SWARM_INITIAL_LAUNCH_LIMIT_ENV, RODER_AGENT_SWARM_LAUNCH_INTERVAL_MS_ENV,
    RODER_AGENT_SWARM_MAX_CONCURRENCY_ENV, RODER_AGENT_SWARM_MAX_SUBAGENTS_ENV,
    RODER_AGENT_SWARM_RATE_LIMIT_BASE_BACKOFF_MS_ENV, RODER_AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_ENV,
    RODER_AGENT_SWARM_RATE_LIMIT_RECOVERY_INTERVAL_MS_ENV,
    RODER_AGENT_SWARM_RATE_LIMIT_SHRINK_INTERVAL_MS_ENV,
    RODER_LIFECYCLE_CANCEL_TASKS_ON_SESSION_END_ENV,
    RODER_LIFECYCLE_MAX_COMPLETED_PROCESS_DIAGNOSTICS_ENV,
    RODER_LIFECYCLE_PROCESS_GRACE_TIMEOUT_MS_ENV, RODER_LIFECYCLE_PROCESS_KILL_TIMEOUT_MS_ENV,
    RODER_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS_ENV, ReliabilityConfig, ResolvedLifecycleConfig,
    SpeedPolicyConfig, SubagentsConfig, SubagentsDiskConfig, resolve_agent_swarm_config,
    resolve_agent_swarm_config_with, resolve_lifecycle_config, resolve_lifecycle_config_with,
};
pub use search::{
    SearchIndexConfig, WEB_SEARCH_PROVIDERS, WebSearchConfig, WebSearchKeyChoice,
    WebSearchProviderConfig, WebSearchProviderStatusEntry, WebSearchRouterSnapshot,
    default_web_search_api_key_env, save_web_search_external_provider,
    save_web_search_external_provider_to_path, save_web_search_mode, save_web_search_mode_to_path,
    save_web_search_provider_enabled, save_web_search_provider_enabled_to_path,
    synthetic_web_search_borrowed_key, web_search_router_snapshot,
};
pub use storage::{
    HonchoMemoriesConfig, KnowledgeConfig, MemoriesConfig, MysqlSessionConfig,
    PostgresSessionConfig, SessionsConfig,
};
pub use tools::{
    AppServerAutomationsConfig, AppServerConfig, BrowserUseConfig, CommandsConfig, ForksConfig,
    ImageGenerationConfig, ImageProviderConfig, MediaConfig, NotificationSinkConfig,
    NotificationsConfig, PolicyAutoApproveConfig, PolicyModesConfig, RODER_FORK_BASE_DIR_ENV,
    RODER_FORK_PROVIDER_ENV, RemoteRunnerDestinationConfig, RemoteRunnersConfig, ReviewConfig,
    ToolsConfig, TuiConfig, TuiDiffConfig, TuiPaletteConfig, TuiStatusConfig,
    default_fork_provider,
};
pub use validation::validate_media_config;
pub use workflow_import::{WorkflowScanOptions, scan_workflow_imports};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    pub backend: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub runtime_profile: Option<String>,
    pub auto_compact_token_limit: Option<u32>,
    /// Optional GPT and Claude context window; absent uses the model catalog default.
    pub model_context_window: Option<u32>,
    pub reliability: Option<ReliabilityConfig>,
    pub speed_policy: Option<SpeedPolicyConfig>,
    pub inference_router: Option<InferenceRouterConfig>,
    pub web_search: Option<WebSearchConfig>,
    pub tool_search: Option<ToolSearchConfig>,
    pub dynamic_workflows: Option<DynamicWorkflowsConfig>,
    pub context: Option<ContextConfig>,
    pub sessions: Option<SessionsConfig>,
    pub subagents: Option<SubagentsConfig>,
    /// Agent-swarm scheduler tuning (`[agent_swarm]`, roadmap phase 104).
    pub agent_swarm: Option<AgentSwarmConfig>,
    pub policy_modes: Option<PolicyModesConfig>,
    pub commands: Option<CommandsConfig>,
    pub tools: Option<ToolsConfig>,
    pub search_index: Option<SearchIndexConfig>,
    pub notifications: Option<NotificationsConfig>,
    /// Shutdown, process-drain, and task-cancellation policy (`[lifecycle]`).
    pub lifecycle: Option<LifecycleConfig>,
    pub tui: Option<TuiConfig>,
    pub app_server: Option<AppServerConfig>,
    pub remote_runners: Option<RemoteRunnersConfig>,
    /// browser-use browser provider (`[browser_use]`), off unless enabled.
    pub browser_use: Option<BrowserUseConfig>,
    /// Remote desktop computer use (`[cua]`), opt in.
    pub cua: Option<cua::CuaConfig>,
    pub media: Option<MediaConfig>,
    pub memories: Option<MemoriesConfig>,
    /// Project knowledge base (`[knowledge]`); markdown engine by default.
    pub knowledge: Option<KnowledgeConfig>,
    #[serde(default)]
    pub embedding_providers: HashMap<String, EmbeddingProviderConfig>,
    pub agent_teams: Option<AgentTeamsConfig>,
    pub skills: Option<roder_skills::SkillsConfig>,
    #[serde(default)]
    pub providers: HashMap<String, ProviderConfig>,
    #[serde(default)]
    pub models: HashMap<roder_api::ModelRef, ModelConfig>,
    #[serde(default)]
    pub model_profiles: HashMap<roder_api::ModelRef, ModelHarnessProfileConfig>,
    /// Process-hosted extensions (`[[process_extensions]]`), installed
    /// through `roder-ext-process-host` as ordinary registry extensions.
    #[serde(default)]
    pub process_extensions: Vec<roder_api::process_extension::ProcessExtensionConfig>,
    /// Package install settings (`[packages]`), e.g. the npm wrapper command.
    pub packages: Option<packages::PackagesConfig>,
    /// Local usage analytics (`[analytics]`); local-only, enabled by default.
    pub analytics: Option<analytics::AnalyticsConfig>,
    /// Workspace fork providers (`[forks]`).
    pub forks: Option<ForksConfig>,
    /// Read-only code review and its publishers (`[review]`).
    pub review: Option<ReviewConfig>,
    /// Remote agent-node connection profiles (`[[agent_nodes]]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_nodes: Vec<agent_node::AgentNodeProfile>,
}

impl Config {
    /// Resolve the configured default model reference, accepting either
    /// canonical `model = "<backend>/<provider>/<model_id>"` or separate
    /// `backend` (defaulting to `"roder"`), `provider`, and `model` fields.
    pub fn default_model_ref(&self) -> anyhow::Result<Option<roder_api::ModelRef>> {
        let raw_model = self
            .model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let raw_backend = self
            .backend
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let raw_provider = self
            .provider
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let Some(model_str) = raw_model else {
            if raw_provider
                .is_some_and(|p| p.eq_ignore_ascii_case(roder_api::catalog::PROVIDER_AUTO))
            {
                return Ok(Some(roder_api::ModelRef::auto()));
            }
            return Ok(None);
        };

        if let Some(provider_str) = raw_provider {
            let expected_backend = raw_backend
                .map(roder_api::normalize_backend_id)
                .unwrap_or_else(|| roder_api::BACKEND_RODER.to_string());
            let provider = roder_api::catalog::normalize_provider_id(provider_str);
            if provider == roder_api::catalog::PROVIDER_AUTO
                && (model_str.eq_ignore_ascii_case(roder_api::catalog::MODEL_AUTO)
                    || model_str.eq_ignore_ascii_case("roder/auto/auto"))
            {
                return Ok(Some(roder_api::ModelRef::auto()));
            }
            if let Ok(parsed) = roder_api::ModelRef::parse(model_str)
                && roder_api::is_built_in_backend(&parsed.backend)
            {
                if raw_backend.is_some() && parsed.backend != expected_backend {
                    anyhow::bail!(
                        "config backend {expected_backend:?} conflicts with model reference {parsed:?}"
                    );
                }
                if parsed.provider != provider {
                    anyhow::bail!(
                        "config provider {provider:?} conflicts with model reference {parsed:?}"
                    );
                }
                return Ok(Some(parsed));
            }
            return Ok(Some(roder_api::ModelRef::new(
                expected_backend,
                provider,
                model_str,
            )?));
        }

        let parsed = roder_api::ModelRef::parse_or_auto(model_str)?;
        if let Some(backend_str) = raw_backend {
            let expected_backend = roder_api::normalize_backend_id(backend_str);
            if parsed.backend != expected_backend {
                anyhow::bail!(
                    "config backend {expected_backend:?} conflicts with model reference {parsed:?}"
                );
            }
        }
        Ok(Some(parsed))
    }
}

pub(crate) use loader::{config_path, load_config_file_from_path, save_config_file_to_path};

pub(crate) fn default_true() -> bool {
    true
}
