use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::Config;
use crate::default_true;
use crate::loader::{config_path, load_config, provider_api_key, update_config_file};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebSearchConfig {
    #[serde(default)]
    pub enabled: bool,
    pub mode: Option<String>,
    pub provider: Option<String>,
    #[serde(default)]
    pub canonical_tool: bool,
    #[serde(default)]
    pub namespaced_tools: bool,
    pub max_results: Option<u8>,
    pub timeout_seconds: Option<u64>,
    #[serde(default)]
    pub firecrawl: WebSearchProviderConfig,
    #[serde(default)]
    pub perplexity: WebSearchProviderConfig,
    #[serde(default)]
    pub tavily: WebSearchProviderConfig,
    #[serde(default)]
    pub parallel: WebSearchProviderConfig,
    #[serde(default)]
    pub synthetic: WebSearchProviderConfig,
}

impl Default for WebSearchConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: None,
            provider: None,
            canonical_tool: true,
            namespaced_tools: false,
            max_results: None,
            timeout_seconds: None,
            firecrawl: WebSearchProviderConfig::default(),
            perplexity: WebSearchProviderConfig::default(),
            tavily: WebSearchProviderConfig::default(),
            parallel: WebSearchProviderConfig::default(),
            synthetic: WebSearchProviderConfig::default(),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebSearchProviderConfig {
    #[serde(default)]
    pub enabled: bool,
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    pub project: Option<String>,
    pub project_env: Option<String>,
    pub search_depth: Option<String>,
    pub mode: Option<String>,
    #[serde(default)]
    pub debug_raw_response: bool,
}

/// External web-search providers supported by the provider router, in display
/// order.
pub const WEB_SEARCH_PROVIDERS: &[&str] =
    &["firecrawl", "tavily", "perplexity", "parallel", "synthetic"];

/// Canonical API-key environment variable for a built-in web-search provider,
/// used when the provider config does not override `api_key_env`.
pub fn default_web_search_api_key_env(provider: &str) -> Option<&'static str> {
    match provider {
        "firecrawl" => Some("FIRECRAWL_API_KEY"),
        "tavily" => Some("TAVILY_API_KEY"),
        "perplexity" => Some("PERPLEXITY_API_KEY"),
        "parallel" => Some("PARALLEL_API_KEY"),
        "synthetic" => Some("SYNTHETIC_API_KEY"),
        _ => None,
    }
}

impl WebSearchProviderConfig {
    /// True when an API key is resolvable for this provider, either from an
    /// inline `api_key`, an `api_key_env` indirection, or the provided
    /// canonical fallback env var.
    pub fn is_configured(&self, fallback_env: Option<&str>) -> bool {
        let has_inline = self
            .api_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if has_inline {
            return true;
        }
        let env_name = self.api_key_env.as_deref().or(fallback_env);
        env_name
            .and_then(|name| std::env::var(name).ok())
            .map(|value| value.trim().to_string())
            .is_some_and(|value| !value.is_empty())
    }
}

impl WebSearchConfig {
    pub fn provider_config(&self, provider: &str) -> Option<&WebSearchProviderConfig> {
        match provider {
            "firecrawl" => Some(&self.firecrawl),
            "tavily" => Some(&self.tavily),
            "perplexity" => Some(&self.perplexity),
            "parallel" => Some(&self.parallel),
            "synthetic" => Some(&self.synthetic),
            _ => None,
        }
    }

    pub fn provider_config_mut(&mut self, provider: &str) -> Option<&mut WebSearchProviderConfig> {
        match provider {
            "firecrawl" => Some(&mut self.firecrawl),
            "tavily" => Some(&mut self.tavily),
            "perplexity" => Some(&mut self.perplexity),
            "parallel" => Some(&mut self.parallel),
            "synthetic" => Some(&mut self.synthetic),
            _ => None,
        }
    }

    /// True when an API key is resolvable for the named provider.
    pub fn provider_configured(&self, provider: &str) -> bool {
        self.provider_config(provider)
            .map(|cfg| cfg.is_configured(default_web_search_api_key_env(provider)))
            .unwrap_or(false)
    }

    /// Build the external provider-router snapshot from this config: whether the
    /// router is active, the active provider, and per-provider enabled/configured
    /// status. Shared by the app-server `settings/get` response and the TUI
    /// config-only fallback so both surfaces agree.
    pub fn router_snapshot(&self) -> WebSearchRouterSnapshot {
        let external_enabled = self.mode.as_deref() == Some("external");
        let active_provider = self.provider.clone();
        let providers = WEB_SEARCH_PROVIDERS
            .iter()
            .map(|id| WebSearchProviderStatusEntry {
                id: (*id).to_string(),
                enabled: self.provider_config(id).map(|c| c.enabled).unwrap_or(false),
                configured: self.provider_configured(id),
                active: external_enabled && active_provider.as_deref() == Some(*id),
            })
            .collect();
        WebSearchRouterSnapshot {
            external_enabled,
            external_provider: external_enabled.then_some(active_provider).flatten(),
            providers,
        }
    }
}

/// Provider-agnostic external web-search router snapshot. Mapped into the
/// app-server protocol types and the TUI menu without coupling `roder-config`
/// to `roder-protocol`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebSearchRouterSnapshot {
    pub external_enabled: bool,
    pub external_provider: Option<String>,
    pub providers: Vec<WebSearchProviderStatusEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchProviderStatusEntry {
    pub id: String,
    pub enabled: bool,
    pub configured: bool,
    pub active: bool,
}

/// Load the external web-search router snapshot from user config, returning the
/// default (all providers listed, none active) when config is missing or
/// unreadable.
///
/// The synthetic web-search provider shares `SYNTHETIC_API_KEY` with the
/// synthetic inference provider, so it reports as configured once the user has
/// pasted their synthetic provider key (saved under `[providers.synthetic]`),
/// even when `[web_search.synthetic]` carries no separate key.
pub fn web_search_router_snapshot() -> WebSearchRouterSnapshot {
    let config = load_config().ok();
    let web = config
        .as_ref()
        .and_then(|config| config.web_search.clone())
        .unwrap_or_default();
    let mut snapshot = web.router_snapshot();
    let borrows_synthetic_key = config
        .as_ref()
        .map(synthetic_provider_key_present)
        .unwrap_or(false);
    if borrows_synthetic_key
        && let Some(entry) = snapshot.providers.iter_mut().find(|p| p.id == "synthetic")
    {
        entry.configured = true;
    }
    snapshot
}

fn synthetic_provider_key_present(config: &Config) -> bool {
    if let Some(entry) = config.providers.get("synthetic") {
        let has_inline = entry
            .api_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if has_inline {
            return true;
        }
        if let Some(env_name) = entry.api_key_env.as_deref()
            && std::env::var(env_name)
                .ok()
                .map(|value| value.trim().to_string())
                .is_some_and(|value| !value.is_empty())
        {
            return true;
        }
    }
    ["SYNTHETIC_API_KEY", "RODER_SYNTHETIC_API_KEY"]
        .iter()
        .any(|name| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .is_some_and(|value| !value.is_empty())
        })
}

/// API key the synthetic web-search provider can borrow from the synthetic
/// inference provider, resolved at runtime so pasting the provider key is enough
/// to enable synthetic web search without re-entering it under
/// `[web_search.synthetic]`. Returns the stored `[providers.synthetic]` key when
/// present, otherwise the canonical synthetic env vars.
pub fn synthetic_web_search_borrowed_key() -> Option<String> {
    if let Some(key) = provider_api_key("synthetic") {
        return Some(key);
    }
    ["SYNTHETIC_API_KEY", "RODER_SYNTHETIC_API_KEY"]
        .iter()
        .find_map(|name| {
            std::env::var(name).ok().and_then(|value| {
                let value = value.trim();
                (!value.is_empty()).then(|| value.to_string())
            })
        })
}

/// Enable a built-in web-search provider's sub-section in user config without
/// changing the active router. Used to auto-set-up synthetic web search when the
/// synthetic inference provider key is configured.
pub fn save_web_search_provider_enabled(provider: &str, enabled: bool) -> anyhow::Result<()> {
    save_web_search_provider_enabled_to_path(config_path(), provider, enabled)
}

pub fn save_web_search_provider_enabled_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    enabled: bool,
) -> anyhow::Result<()> {
    let provider = provider.trim();
    if !WEB_SEARCH_PROVIDERS.contains(&provider) {
        anyhow::bail!("unknown web search provider: {provider}");
    }
    update_config_file(path, |config| {
        let web_search = config.web_search.get_or_insert_with(Default::default);
        if let Some(provider_config) = web_search.provider_config_mut(provider) {
            provider_config.enabled = enabled;
        }
    })
}

pub fn save_web_search_mode(mode: &str) -> anyhow::Result<()> {
    save_web_search_mode_to_path(config_path(), mode)
}

pub fn save_web_search_mode_to_path(path: impl AsRef<Path>, mode: &str) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config.web_search.get_or_insert_with(Default::default).mode = Some(mode.to_string());
    })
}

/// Activate an external web-search provider in user config: enable the
/// `[web_search]` router, set `mode = "external"`, select `provider`, and
/// enable that provider's sub-section. `api_key` replaces the provider's saved key;
/// `None` keeps it. Returns an error for unknown providers and blank keys.
pub fn save_web_search_external_provider(
    provider: &str,
    api_key: Option<&str>,
) -> anyhow::Result<()> {
    save_web_search_external_provider_to_path(config_path(), provider, api_key)
}

pub fn save_web_search_external_provider_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    api_key: Option<&str>,
) -> anyhow::Result<()> {
    let provider = provider.trim();
    if !WEB_SEARCH_PROVIDERS.contains(&provider) {
        anyhow::bail!("unknown web search provider: {provider}");
    }
    let api_key = api_key.map(str::trim);
    if api_key.is_some_and(str::is_empty) {
        anyhow::bail!("API key is required");
    }
    update_config_file(path, |config| {
        let web_search = config.web_search.get_or_insert_with(Default::default);
        web_search.enabled = true;
        web_search.mode = Some("external".to_string());
        web_search.provider = Some(provider.to_string());
        if let Some(provider_config) = web_search.provider_config_mut(provider) {
            provider_config.enabled = true;
            if let Some(api_key) = api_key {
                provider_config.api_key = Some(api_key.to_string());
            }
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchIndexConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub max_file_bytes: Option<u64>,
    #[serde(default)]
    pub ignored_globs: Vec<String>,
    pub rebuild_concurrency: Option<usize>,
    pub max_index_bytes: Option<u64>,
}

impl Default for SearchIndexConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_file_bytes: Some(1_048_576),
            ignored_globs: Vec::new(),
            rebuild_concurrency: Some(4),
            max_index_bytes: Some(512 * 1_048_576),
        }
    }
}
