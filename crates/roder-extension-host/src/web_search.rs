use std::sync::Arc;

use anyhow::Context;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistry, ExtensionRegistryBuilder, ProvidedService,
    RoderExtension, ToolProviderId,
};
use roder_api::tools::{LiveTools, ToolContributor, ToolRegistry};
#[cfg(feature = "firecrawl-search")]
use roder_ext_firecrawl_search::{FirecrawlSearchConfig, FirecrawlSearchExtension};
#[cfg(feature = "parallel-search")]
use roder_ext_parallel_search::{ParallelSearchConfig, ParallelSearchExtension};
#[cfg(feature = "perplexity-search")]
use roder_ext_perplexity_search::{PerplexitySearchConfig, PerplexitySearchExtension};
#[cfg(feature = "synthetic-search")]
use roder_ext_synthetic_search::{SyntheticSearchConfig, SyntheticSearchExtension};
use roder_ext_tavily_search::{TavilySearchConfig, TavilySearchExtension};
use roder_ext_web_search::{
    WebSearchRouterConfig, WebSearchRouterExtension, WebSearchRouterProvider,
};
use roder_web_search::WebSearchProviderKind;

mod config;
pub use config::{ResolvedWebSearchConfig, resolve_web_search_config};

const TOOL_PROVIDER_ID: &str = "web-search";
const WEB_SEARCH_DEFAULT_MAX_RESULTS: u8 = 5;
const WEB_SEARCH_MAX_RESULTS_LIMIT: u8 = 20;

#[derive(Debug, Clone, Default)]
pub struct DefaultWebSearchConfig {
    pub enabled: bool,
    pub provider: Option<WebSearchProviderKind>,
    pub firecrawl: DefaultWebSearchProviderConfig,
    pub perplexity: DefaultWebSearchProviderConfig,
    pub tavily: DefaultWebSearchProviderConfig,
    pub parallel: DefaultWebSearchProviderConfig,
    pub synthetic: DefaultWebSearchProviderConfig,
    pub timeout_seconds: Option<u64>,
    pub max_results: Option<u8>,
    pub namespaced_tools: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DefaultWebSearchProviderConfig {
    pub enabled: bool,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub project_id: Option<String>,
    pub search_depth: Option<String>,
    pub mode: Option<String>,
    pub debug_raw_response: bool,
}

/// Contributes whichever web search tools the current settings call for. It is
/// always installed, so [`apply_web_search_config`] can turn external search on
/// or switch providers without a restart.
struct WebSearchExtension {
    tools: LiveTools,
}

impl RoderExtension for WebSearchExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-web-search",
            "Web Search",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Web search through the external provider chosen in settings")
        .provides(ProvidedService::ToolProvider(TOOL_PROVIDER_ID.to_string()))
        .network_capability("web")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(Arc::new(WebSearchContributor {
            tools: self.tools.clone(),
        }));
        Ok(())
    }
}

struct WebSearchContributor {
    tools: LiveTools,
}

impl ToolContributor for WebSearchContributor {
    fn id(&self) -> ToolProviderId {
        TOOL_PROVIDER_ID.to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register_live(self.tools.clone())
    }

    fn live_tools(&self) -> Option<&LiveTools> {
        Some(&self.tools)
    }
}

pub(crate) fn install_web_search(
    builder: &mut ExtensionRegistryBuilder,
    config: Option<&DefaultWebSearchConfig>,
) -> anyhow::Result<()> {
    let tools = LiveTools::default();
    match web_search_tools(config) {
        Ok(selected) => tools.replace(selected),
        // The settings menu can save a provider that this build or machine cannot use. Failing
        // here would also lock the user out of the menu that fixes it.
        Err(error) => eprintln!("warning: web search is off: {error}"),
    }
    builder.install(WebSearchExtension { tools })
}

/// Switches a running registry to `config`; `None` removes the web search tools.
/// On error the current tools stay in place.
pub fn apply_web_search_config(
    registry: &ExtensionRegistry,
    config: Option<&DefaultWebSearchConfig>,
) -> anyhow::Result<()> {
    let live = registry
        .tools
        .iter()
        .filter(|contributor| contributor.id() == TOOL_PROVIDER_ID)
        .find_map(|contributor| contributor.live_tools());
    let Some(live) = live else {
        anyhow::ensure!(
            config.is_none(),
            "external web search is not installed in this app-server"
        );
        return Ok(());
    };
    live.replace(web_search_tools(config)?);
    Ok(())
}

fn web_search_tools(config: Option<&DefaultWebSearchConfig>) -> anyhow::Result<ToolRegistry> {
    let mut tools = ToolRegistry::default();
    if let Some(config) = config.filter(|config| config.enabled) {
        let mut backends = ExtensionRegistryBuilder::new();
        install_backends(&mut backends, config)?;
        for contributor in &backends.tools {
            contributor
                .contribute(&mut tools)
                .with_context(|| format!("tool contributor {} failed", contributor.id()))?;
        }
    }
    Ok(tools)
}

fn install_backends(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultWebSearchConfig,
) -> anyhow::Result<()> {
    reject_configured_backends_not_built_in(config)?;
    let selected = resolve_selected_web_search_provider(config)?;
    builder.install(WebSearchRouterExtension::new(WebSearchRouterConfig {
        provider: selected.clone(),
        max_results: config
            .max_results
            .unwrap_or(WEB_SEARCH_DEFAULT_MAX_RESULTS)
            .clamp(1, WEB_SEARCH_MAX_RESULTS_LIMIT),
    }))?;

    // Parallel contributes extract (plus namespaced search) in addition to the
    // canonical web_search router. Install it for the selected Parallel provider
    // even when namespaced_tools is off so parallel_extract is available.
    #[cfg(feature = "parallel-search")]
    if let (WebSearchRouterProvider::Parallel(provider_config), false) =
        (&selected, config.namespaced_tools)
    {
        builder.install(ParallelSearchExtension::with_config(
            provider_config.clone(),
        ))?;
    }

    if config.namespaced_tools {
        install_namespaced_web_search_tools(builder, config)?;
    }

    Ok(())
}

fn resolve_selected_web_search_provider(
    config: &DefaultWebSearchConfig,
) -> anyhow::Result<WebSearchRouterProvider> {
    if let Some(provider) = config.provider {
        if !compiled_in(provider) {
            anyhow::bail!(
                "web_search provider {:?} is not built into this Roder distribution",
                provider.as_str()
            );
        }
        return provider_from_config(config, provider).ok_or_else(|| {
            anyhow::anyhow!(
                "web_search provider {:?} is enabled but no API key was configured",
                provider.as_str()
            )
        });
    }

    let providers = [
        WebSearchProviderKind::Firecrawl,
        WebSearchProviderKind::Perplexity,
        WebSearchProviderKind::Tavily,
        WebSearchProviderKind::Parallel,
        WebSearchProviderKind::Synthetic,
    ]
    .into_iter()
    .filter_map(|provider| provider_from_config(config, provider))
    .collect::<Vec<_>>();

    match providers.as_slice() {
        [] => anyhow::bail!("web_search is enabled but no provider API key was configured"),
        [provider] => Ok(provider.clone()),
        _ => anyhow::bail!(
            "web_search.provider must be set when multiple web search providers are configured"
        ),
    }
}

fn install_namespaced_web_search_tools(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultWebSearchConfig,
) -> anyhow::Result<()> {
    for kind in [
        WebSearchProviderKind::Firecrawl,
        WebSearchProviderKind::Perplexity,
        WebSearchProviderKind::Tavily,
        WebSearchProviderKind::Parallel,
        WebSearchProviderKind::Synthetic,
    ] {
        match provider_from_config(config, kind) {
            #[cfg(feature = "firecrawl-search")]
            Some(WebSearchRouterProvider::Firecrawl(provider_config)) => {
                builder.install(FirecrawlSearchExtension::with_config(provider_config))?;
            }
            #[cfg(feature = "perplexity-search")]
            Some(WebSearchRouterProvider::Perplexity(provider_config)) => {
                builder.install(PerplexitySearchExtension::with_config(provider_config))?;
            }
            Some(WebSearchRouterProvider::Tavily(provider_config)) => {
                builder.install(TavilySearchExtension::with_config(provider_config))?;
            }
            #[cfg(feature = "parallel-search")]
            Some(WebSearchRouterProvider::Parallel(provider_config)) => {
                builder.install(ParallelSearchExtension::with_config(provider_config))?;
            }
            #[cfg(feature = "synthetic-search")]
            Some(WebSearchRouterProvider::Synthetic(provider_config)) => {
                builder.install(SyntheticSearchExtension::with_config(provider_config))?;
            }
            None => {}
        }
    }
    Ok(())
}

/// Without a selected provider, a backend with an API key is an explicit
/// request; if this build leaves it out, say so instead of quietly picking
/// another backend. With one selected, other keys do not matter: Synthetic's,
/// for example, may only be there for its models.
fn reject_configured_backends_not_built_in(config: &DefaultWebSearchConfig) -> anyhow::Result<()> {
    if config.provider.is_some() {
        return Ok(());
    }
    for (kind, provider_config) in [
        (WebSearchProviderKind::Firecrawl, &config.firecrawl),
        (WebSearchProviderKind::Perplexity, &config.perplexity),
        (WebSearchProviderKind::Parallel, &config.parallel),
        (WebSearchProviderKind::Synthetic, &config.synthetic),
    ] {
        let configured = provider_config
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty());
        if configured && !compiled_in(kind) {
            anyhow::bail!(
                "web_search provider {:?} is not built into this Roder distribution",
                kind.as_str()
            );
        }
    }
    Ok(())
}

/// Whether this build can use the web search provider with this config id.
pub fn web_search_provider_built_in(id: &str) -> bool {
    [
        WebSearchProviderKind::Firecrawl,
        WebSearchProviderKind::Tavily,
        WebSearchProviderKind::Perplexity,
        WebSearchProviderKind::Parallel,
        WebSearchProviderKind::Synthetic,
    ]
    .into_iter()
    .any(|provider| provider.as_str() == id && compiled_in(provider))
}

/// Whether this build includes the provider's backend. Tavily is always
/// built in; the others follow their Cargo features.
fn compiled_in(provider: WebSearchProviderKind) -> bool {
    match provider {
        WebSearchProviderKind::Tavily => true,
        WebSearchProviderKind::Firecrawl => cfg!(feature = "firecrawl-search"),
        WebSearchProviderKind::Perplexity => cfg!(feature = "perplexity-search"),
        WebSearchProviderKind::Parallel => cfg!(feature = "parallel-search"),
        WebSearchProviderKind::Synthetic => cfg!(feature = "synthetic-search"),
        WebSearchProviderKind::Custom => false,
    }
}

fn provider_from_config(
    config: &DefaultWebSearchConfig,
    provider: WebSearchProviderKind,
) -> Option<WebSearchRouterProvider> {
    let provider_config = match provider {
        WebSearchProviderKind::Firecrawl => &config.firecrawl,
        WebSearchProviderKind::Perplexity => &config.perplexity,
        WebSearchProviderKind::Tavily => &config.tavily,
        WebSearchProviderKind::Parallel => &config.parallel,
        WebSearchProviderKind::Synthetic => &config.synthetic,
        WebSearchProviderKind::Custom => return None,
    };
    let api_key = provider_config.api_key.as_deref()?.trim();
    if api_key.is_empty() {
        return None;
    }
    let timeout_seconds = config.timeout_seconds.unwrap_or(20);
    match provider {
        #[cfg(feature = "firecrawl-search")]
        WebSearchProviderKind::Firecrawl => {
            let mut cfg = FirecrawlSearchConfig::new(api_key).with_timeout_seconds(timeout_seconds);
            if let Some(base_url) = provider_config.base_url.as_deref() {
                cfg = cfg.with_base_url(base_url);
            }
            cfg = cfg.with_debug_raw_response(provider_config.debug_raw_response);
            Some(WebSearchRouterProvider::Firecrawl(cfg))
        }
        #[cfg(feature = "perplexity-search")]
        WebSearchProviderKind::Perplexity => {
            let mut cfg =
                PerplexitySearchConfig::new(api_key).with_timeout_seconds(timeout_seconds);
            if let Some(base_url) = provider_config.base_url.as_deref() {
                cfg = cfg.with_base_url(base_url);
            }
            cfg = cfg.with_debug_raw_response(provider_config.debug_raw_response);
            Some(WebSearchRouterProvider::Perplexity(cfg))
        }
        WebSearchProviderKind::Tavily => {
            let mut cfg = TavilySearchConfig::new(api_key).with_timeout_seconds(timeout_seconds);
            if let Some(base_url) = provider_config.base_url.as_deref() {
                cfg = cfg.with_base_url(base_url);
            }
            if let Some(project_id) = provider_config.project_id.as_deref() {
                cfg = cfg.with_project_id(project_id);
            }
            if let Some(search_depth) = provider_config.search_depth.as_deref() {
                cfg = cfg.with_search_depth(search_depth);
            }
            cfg = cfg.with_debug_raw_response(provider_config.debug_raw_response);
            Some(WebSearchRouterProvider::Tavily(cfg))
        }
        #[cfg(feature = "parallel-search")]
        WebSearchProviderKind::Parallel => {
            let mut cfg = ParallelSearchConfig::new(api_key).with_timeout_seconds(timeout_seconds);
            if let Some(base_url) = provider_config.base_url.as_deref() {
                cfg = cfg.with_base_url(base_url);
            }
            if let Some(mode) = provider_config.mode.as_deref() {
                cfg = cfg.with_mode(mode);
            }
            cfg = cfg.with_debug_raw_response(provider_config.debug_raw_response);
            Some(WebSearchRouterProvider::Parallel(cfg))
        }
        #[cfg(feature = "synthetic-search")]
        WebSearchProviderKind::Synthetic => {
            let mut cfg = SyntheticSearchConfig::new(api_key).with_timeout_seconds(timeout_seconds);
            if let Some(base_url) = provider_config.base_url.as_deref() {
                cfg = cfg.with_base_url(base_url);
            }
            cfg = cfg.with_debug_raw_response(provider_config.debug_raw_response);
            Some(WebSearchRouterProvider::Synthetic(cfg))
        }
        // Custom, plus any backend this build leaves out.
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

#[cfg(test)]
mod tests;
