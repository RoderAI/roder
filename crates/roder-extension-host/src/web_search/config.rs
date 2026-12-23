use roder_api::inference::HostedWebSearchConfig;
use roder_web_search::WebSearchProviderKind;

use super::{DefaultWebSearchConfig, DefaultWebSearchProviderConfig};

/// Where web search runs, resolved from user config and the environment.
#[derive(Debug, Clone)]
pub struct ResolvedWebSearchConfig {
    pub external: Option<DefaultWebSearchConfig>,
    pub hosted: HostedWebSearchConfig,
}

pub fn resolve_web_search_config(
    cfg: Option<&roder_config::WebSearchConfig>,
) -> anyhow::Result<ResolvedWebSearchConfig> {
    let Some(cfg) = cfg else {
        return Ok(ResolvedWebSearchConfig {
            external: None,
            hosted: HostedWebSearchConfig::cached(),
        });
    };

    match web_search_mode(cfg)? {
        ResolvedWebSearchMode::HostedCached => Ok(ResolvedWebSearchConfig {
            external: None,
            hosted: HostedWebSearchConfig::cached(),
        }),
        ResolvedWebSearchMode::HostedLive => Ok(ResolvedWebSearchConfig {
            external: None,
            hosted: HostedWebSearchConfig::live(),
        }),
        ResolvedWebSearchMode::External => Ok(ResolvedWebSearchConfig {
            external: Some(resolve_external_web_search_config(cfg)?),
            hosted: HostedWebSearchConfig::disabled(),
        }),
        ResolvedWebSearchMode::Disabled => Ok(ResolvedWebSearchConfig {
            external: None,
            hosted: HostedWebSearchConfig::disabled(),
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedWebSearchMode {
    HostedCached,
    HostedLive,
    External,
    Disabled,
}

fn web_search_mode(cfg: &roder_config::WebSearchConfig) -> anyhow::Result<ResolvedWebSearchMode> {
    match cfg.mode.as_deref().map(normalize_mode) {
        Some(mode) if matches!(mode.as_str(), "codex" | "hosted" | "native" | "cached") => {
            Ok(ResolvedWebSearchMode::HostedCached)
        }
        Some(mode) if mode == "live" => Ok(ResolvedWebSearchMode::HostedLive),
        Some(mode) if matches!(mode.as_str(), "external" | "router" | "local") => {
            Ok(ResolvedWebSearchMode::External)
        }
        Some(mode) if matches!(mode.as_str(), "disabled" | "off" | "none" | "false") => {
            Ok(ResolvedWebSearchMode::Disabled)
        }
        Some(mode) => anyhow::bail!(
            "unsupported web_search.mode {mode:?}; expected codex, hosted, cached, live, external, or disabled"
        ),
        None if cfg
            .provider
            .as_deref()
            .is_some_and(is_hosted_web_search_provider) =>
        {
            Ok(ResolvedWebSearchMode::HostedCached)
        }
        None if cfg.enabled || cfg.provider.is_some() => Ok(ResolvedWebSearchMode::External),
        None => Ok(ResolvedWebSearchMode::Disabled),
    }
}

fn is_hosted_web_search_provider(provider: &str) -> bool {
    matches!(
        normalize_mode(provider).as_str(),
        "codex" | "openai" | "hosted" | "native"
    )
}

fn normalize_mode(mode: &str) -> String {
    mode.trim().to_ascii_lowercase().replace(['-', '_'], "")
}

fn resolve_external_web_search_config(
    cfg: &roder_config::WebSearchConfig,
) -> anyhow::Result<DefaultWebSearchConfig> {
    let provider = match cfg.provider.as_deref() {
        Some(provider) => Some(parse_web_search_provider(provider)?),
        None => None,
    };
    Ok(DefaultWebSearchConfig {
        enabled: true,
        provider,
        firecrawl: resolve_web_search_provider_config(
            &cfg.firecrawl,
            "FIRECRAWL_API_KEY",
            "FIRECRAWL_BASE_URL",
            None,
        ),
        perplexity: resolve_web_search_provider_config(
            &cfg.perplexity,
            "PERPLEXITY_API_KEY",
            "PERPLEXITY_BASE_URL",
            None,
        ),
        tavily: resolve_web_search_provider_config(
            &cfg.tavily,
            "TAVILY_API_KEY",
            "TAVILY_BASE_URL",
            Some("TAVILY_PROJECT"),
        ),
        parallel: resolve_web_search_provider_config(
            &cfg.parallel,
            "PARALLEL_API_KEY",
            "PARALLEL_BASE_URL",
            None,
        ),
        synthetic: {
            // Synthetic web search borrows the synthetic inference provider key
            // (shared SYNTHETIC_API_KEY), so it works once the provider key is
            // pasted, without a separate [web_search.synthetic] entry.
            let mut resolved = resolve_web_search_provider_config(
                &cfg.synthetic,
                "SYNTHETIC_API_KEY",
                "SYNTHETIC_BASE_URL",
                None,
            );
            if resolved.api_key.is_none() {
                resolved.api_key = roder_config::synthetic_web_search_borrowed_key();
            }
            resolved
        },
        timeout_seconds: cfg.timeout_seconds,
        max_results: cfg.max_results,
        namespaced_tools: cfg.namespaced_tools,
    })
}

fn parse_web_search_provider(provider: &str) -> anyhow::Result<WebSearchProviderKind> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "firecrawl" => Ok(WebSearchProviderKind::Firecrawl),
        "perplexity" => Ok(WebSearchProviderKind::Perplexity),
        "tavily" => Ok(WebSearchProviderKind::Tavily),
        "parallel" | "parallel.ai" | "parallel_ai" => Ok(WebSearchProviderKind::Parallel),
        "synthetic" | "synthetic.new" | "synthetic_ai" => Ok(WebSearchProviderKind::Synthetic),
        _ => anyhow::bail!(
            "unsupported web_search provider {provider:?}; expected firecrawl, perplexity, tavily, parallel, or synthetic"
        ),
    }
}

fn resolve_web_search_provider_config(
    cfg: &roder_config::WebSearchProviderConfig,
    default_api_key_env: &str,
    default_base_url_env: &str,
    default_project_env: Option<&str>,
) -> DefaultWebSearchProviderConfig {
    let api_key_env = cfg.api_key_env.as_deref().unwrap_or(default_api_key_env);
    let base_url_env = default_base_url_env;
    let project_env = cfg.project_env.as_deref().or(default_project_env);
    DefaultWebSearchProviderConfig {
        enabled: cfg.enabled,
        api_key: trim_nonempty(cfg.api_key.clone()).or_else(|| env_nonempty(api_key_env)),
        base_url: trim_nonempty(cfg.base_url.clone()).or_else(|| env_nonempty(base_url_env)),
        project_id: trim_nonempty(cfg.project.clone())
            .or_else(|| project_env.and_then(env_nonempty)),
        search_depth: trim_nonempty(cfg.search_depth.clone()),
        mode: trim_nonempty(cfg.mode.clone()),
        debug_raw_response: cfg.debug_raw_response,
    }
}

fn env_nonempty(key: &str) -> Option<String> {
    trim_nonempty(std::env::var(key).ok())
}

fn trim_nonempty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
