use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use crate::{Config, default_true};

/// `[forks]` config block (roadmap phase 81).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForksConfig {
    /// Default fork provider id (`git-worktree` when absent). Overridable
    /// per-invocation and via `RODER_FORK_PROVIDER`.
    #[serde(default)]
    pub default_provider: Option<String>,
    /// Base directory override for created fork workspaces (providers fall
    /// back to their own defaults, e.g. `<repo>/.roder/worktrees`).
    /// Overridable via `RODER_FORK_BASE_DIR`.
    #[serde(default)]
    pub base_dir: Option<String>,
}

/// `[review]` config block: the read-only review sub-turn and the publishers
/// that can submit its findings.
// `toml::Value` is not `Eq` (it can carry floats), so `[review]` is only
// `PartialEq`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ReviewConfig {
    /// Publisher id used when a publish request does not name one. Omit — or
    /// set `"none"` — to require an explicit choice every time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_publisher: Option<String>,
    /// Model override for the review turn; falls back to the thread's model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// `[review.publishers.<id>]`, one block per publisher, keyed by publisher
    /// id. The shape of each block is owned by the publisher's own crate, so
    /// adding a publisher never requires editing this struct.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub publishers: BTreeMap<String, toml::Value>,
}

impl ReviewConfig {
    /// Raw `[review.publishers.<id>]` block, if the user configured one.
    pub fn publisher(&self, id: &str) -> Option<&toml::Value> {
        self.publishers.get(id)
    }
}

/// Env override for the default fork provider.
pub const RODER_FORK_PROVIDER_ENV: &str = "RODER_FORK_PROVIDER";
/// Env override for the fork base directory.
pub const RODER_FORK_BASE_DIR_ENV: &str = "RODER_FORK_BASE_DIR";

/// Resolves the effective default fork provider: env override, then
/// `[forks].default_provider`, then `git-worktree`.
pub fn default_fork_provider(config: &Config) -> String {
    std::env::var(RODER_FORK_PROVIDER_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            config
                .forks
                .as_ref()
                .and_then(|forks| forks.default_provider.clone())
        })
        .unwrap_or_else(|| "git-worktree".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolicyModesConfig {
    #[serde(default, deserialize_with = "deserialize_saved_policy_mode")]
    pub default: Option<String>,
    pub warn_on_bypass: Option<bool>,
    #[serde(default)]
    pub auto_approve: PolicyAutoApproveConfig,
}

fn deserialize_saved_policy_mode<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    // Do not let a removed restrictive mode fall back to implicit bypass.
    Ok(Option::<String>::deserialize(deserializer)?.map(|mode| {
        if mode.trim().eq_ignore_ascii_case("plan") {
            "default".to_string()
        } else {
            mode
        }
    }))
}

impl Default for PolicyModesConfig {
    fn default() -> Self {
        Self {
            default: Some("bypass".to_string()),
            warn_on_bypass: Some(false),
            auto_approve: PolicyAutoApproveConfig::default(),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolicyAutoApproveConfig {
    #[serde(default)]
    pub default: Vec<String>,
    #[serde(default, alias = "accept_edits")]
    pub accept_all: Vec<String>,
    #[serde(default)]
    pub bypass: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub user_dir: Option<PathBuf>,
    pub workspace_dir: Option<PathBuf>,
    #[serde(default)]
    pub allow_shell_includes: bool,
    #[serde(default)]
    pub allow_url_includes: bool,
    #[serde(default)]
    pub allowed_url_hosts: Vec<String>,
    pub include_timeout_seconds: Option<u64>,
    pub max_include_bytes: Option<usize>,
    #[serde(default = "default_true")]
    pub live_reload: bool,
}

impl Default for CommandsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            user_dir: None,
            workspace_dir: Some(PathBuf::from(".roder/commands")),
            allow_shell_includes: false,
            allow_url_includes: false,
            allowed_url_hosts: Vec::new(),
            include_timeout_seconds: Some(5),
            max_include_bytes: Some(65_536),
            live_reload: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolsConfig {
    #[serde(default = "default_tool_path_scope")]
    pub path_scope: String,
    pub shell: Option<String>,
    #[serde(default)]
    pub allowlist: Vec<String>,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            path_scope: default_tool_path_scope(),
            shell: None,
            allowlist: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub terminal: NotificationSinkConfig,
    #[serde(default)]
    pub desktop: NotificationSinkConfig,
    #[serde(default)]
    pub live_notifications: bool,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            kinds: Vec::new(),
            terminal: NotificationSinkConfig { enabled: true },
            desktop: NotificationSinkConfig { enabled: true },
            live_notifications: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationSinkConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for NotificationSinkConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TuiConfig {
    #[serde(default)]
    pub status: TuiStatusConfig,
    #[serde(default)]
    pub palette: TuiPaletteConfig,
    #[serde(default)]
    pub diff: TuiDiffConfig,
    #[serde(default)]
    pub keymap: HashMap<String, Vec<String>>,
    /// Maximum bounded wait after the local TUI restores the terminal and
    /// requests runtime cleanup. `None` uses the CLI default of five seconds.
    pub shutdown_drain_timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TuiStatusConfig {
    #[serde(default)]
    pub disabled_segments: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TuiPaletteConfig {
    #[serde(default)]
    pub disabled_sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TuiDiffConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for TuiDiffConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppServerConfig {
    #[serde(default)]
    pub automations: AppServerAutomationsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppServerAutomationsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_automation_server_id")]
    pub server_id: String,
    #[serde(default = "default_automation_server_role")]
    pub server_role: String,
    #[serde(default = "default_automation_store_path")]
    pub store_path: PathBuf,
    #[serde(default = "default_automation_tick_seconds")]
    pub tick_seconds: u64,
    #[serde(default = "default_automation_lease_seconds")]
    pub lease_seconds: u64,
    #[serde(default = "default_automation_max_due_per_tick")]
    pub max_due_per_tick: u32,
    #[serde(default = "default_true")]
    pub run_missed_on_startup: bool,
    #[serde(default = "default_true")]
    pub read_api_when_disabled: bool,
    #[serde(default)]
    pub allowed_project_roots: Vec<PathBuf>,
}

impl Default for AppServerAutomationsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            server_id: default_automation_server_id(),
            server_role: default_automation_server_role(),
            store_path: default_automation_store_path(),
            tick_seconds: default_automation_tick_seconds(),
            lease_seconds: default_automation_lease_seconds(),
            max_due_per_tick: default_automation_max_due_per_tick(),
            run_missed_on_startup: true,
            read_api_when_disabled: true,
            allowed_project_roots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteRunnersConfig {
    #[serde(default)]
    pub enabled: bool,
    pub default_destination: Option<String>,
    #[serde(default)]
    pub destinations: HashMap<String, RemoteRunnerDestinationConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteRunnerDestinationConfig {
    pub provider: String,
    #[serde(default)]
    pub config: serde_json::Value,
    #[serde(default)]
    pub secret_env: HashMap<String, String>,
}

/// `[browser_use]`: the browser-use local MCP server as a browser provider.
/// `roder --browser-use` enables it for one session without this block.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserUseConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Run the browser without a window (a visible window is the default).
    #[serde(default)]
    pub headless: bool,
    /// `uvx --from` requirement; defaults to the release Roder's tool table
    /// was built against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Full path to `uvx` when it is not on `PATH`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uvx: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaConfig {
    pub artifacts_dir: Option<PathBuf>,
    pub max_read_bytes: Option<u64>,
    pub image_generation: Option<ImageGenerationConfig>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            artifacts_dir: None,
            max_read_bytes: Some(10 * 1024 * 1024),
            image_generation: None,
        }
    }
}

/// `[media.image_generation]` settings for first-party image providers.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageGenerationConfig {
    pub default_provider: Option<String>,
    pub default_model: Option<String>,
    pub max_outputs: Option<u32>,
    pub max_input_images: Option<u32>,
    #[serde(default)]
    pub providers: BTreeMap<String, ImageProviderConfig>,
}

/// `[media.image_generation.providers.<id>]` overrides for one provider.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageProviderConfig {
    pub enabled: Option<bool>,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
}

fn default_tool_path_scope() -> String {
    "global".to_string()
}

fn default_automation_server_id() -> String {
    "desktop-main".to_string()
}

fn default_automation_server_role() -> String {
    "desktop".to_string()
}

fn default_automation_store_path() -> PathBuf {
    crate::config_dir().join("automations.sqlite3")
}

fn default_automation_tick_seconds() -> u64 {
    30
}

fn default_automation_lease_seconds() -> u64 {
    900
}

fn default_automation_max_due_per_tick() -> u32 {
    10
}
