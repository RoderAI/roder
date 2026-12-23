use roder_api::extension::ExtensionRegistry;

use super::*;
use crate::{DefaultRegistryConfig, build_default_registry};

#[test]
fn default_registry_without_web_search_config_has_no_web_search_tool() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(!names.contains(&"web_search".to_string()));
}

#[test]
fn default_registry_with_one_web_search_provider_installs_canonical_tool() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Tavily),
            tavily: provider_with_key("tavily-key"),
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(names.contains(&"web_search".to_string()));
    assert!(!names.contains(&"tavily_search".to_string()));
}

#[test]
fn an_unusable_web_search_provider_does_not_block_startup() {
    for provider in [
        WebSearchProviderKind::Tavily,
        WebSearchProviderKind::Firecrawl,
    ] {
        let config = DefaultWebSearchConfig {
            enabled: true,
            provider: Some(provider),
            ..DefaultWebSearchConfig::default()
        };
        let error = resolve_selected_web_search_provider(&config)
            .unwrap_err()
            .to_string();
        assert!(error.contains(provider.as_str()), "{error}");

        let registry = build_default_registry(DefaultRegistryConfig {
            web_search: Some(config),
            ..DefaultRegistryConfig::default()
        })
        .unwrap();
        let names = contributed_tool_names(&registry).unwrap();
        assert!(!names.contains(&"web_search".to_string()));
    }
}

#[test]
fn web_search_namespaced_tools_are_opt_in() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Tavily),
            tavily: provider_with_key("tavily-key"),
            namespaced_tools: true,
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(names.contains(&"web_search".to_string()));
    assert!(names.contains(&"tavily_search".to_string()));
}

#[cfg(feature = "parallel-search")]
#[test]
fn parallel_provider_installs_extract_tool_without_namespaced_flag() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Parallel),
            parallel: provider_with_key("parallel-key"),
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(names.contains(&"web_search".to_string()));
    assert!(names.contains(&"parallel_search".to_string()));
    assert!(names.contains(&"parallel_extract".to_string()));
}

#[cfg(feature = "synthetic-search")]
#[test]
fn default_registry_with_synthetic_search_installs_canonical_tool() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Synthetic),
            synthetic: provider_with_key("synthetic-key"),
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(names.contains(&"web_search".to_string()));
    assert!(!names.contains(&"synthetic_search".to_string()));
}

#[cfg(feature = "synthetic-search")]
#[test]
fn synthetic_search_namespaced_tools_are_opt_in() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Synthetic),
            synthetic: provider_with_key("synthetic-key"),
            namespaced_tools: true,
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();

    assert!(names.contains(&"web_search".to_string()));
    assert!(names.contains(&"synthetic_search".to_string()));
}

#[test]
fn web_search_duplicate_tool_registration_fails() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Tavily),
            tavily: provider_with_key("tavily-key"),
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let contributor = registry
        .tools
        .iter()
        .find(|contributor| contributor.id() == "web-search")
        .unwrap();
    let mut tools = roder_api::tools::ToolRegistry::default();

    contributor.contribute(&mut tools).unwrap();
    let err = contributor.contribute(&mut tools).unwrap_err();

    assert!(err.to_string().contains("web_search"));
    assert!(err.to_string().contains("already registered"));
}

#[test]
fn web_search_tool_specs_do_not_expose_secrets() {
    let secret = "secret-tavily-key";
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Tavily),
            tavily: provider_with_key(secret),
            namespaced_tools: true,
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let specs = contributed_tool_specs(&registry).unwrap();
    let text = serde_json::to_string(&specs).unwrap();

    assert!(!text.contains(secret));
    assert!(!text.contains("Authorization"));
    assert!(!text.contains("x-api-key"));
}

#[cfg(not(feature = "synthetic-search"))]
#[test]
fn a_configured_backend_this_build_leaves_out_is_not_replaced_by_another() {
    for provider in [None, Some(WebSearchProviderKind::Synthetic)] {
        let config = DefaultWebSearchConfig {
            enabled: true,
            provider,
            synthetic: provider_with_key("synthetic-key"),
            tavily: provider_with_key("tavily-key"),
            ..DefaultWebSearchConfig::default()
        };
        let error = reject_configured_backends_not_built_in(&config)
            .and_then(|()| resolve_selected_web_search_provider(&config))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("not built into this Roder distribution"),
            "{error}"
        );
        let registry = build_default_registry(DefaultRegistryConfig {
            web_search: Some(config),
            ..DefaultRegistryConfig::default()
        })
        .unwrap();
        let names = contributed_tool_names(&registry).unwrap();
        assert!(!names.contains(&"web_search".to_string()));
    }
}

#[cfg(not(feature = "synthetic-search"))]
#[test]
fn a_key_for_a_missing_backend_does_not_disable_the_selected_one() {
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            provider: Some(WebSearchProviderKind::Tavily),
            synthetic: provider_with_key("shared-with-the-model-provider"),
            tavily: provider_with_key("tavily-key"),
            ..DefaultWebSearchConfig::default()
        }),
        ..DefaultRegistryConfig::default()
    })
    .unwrap();
    let names = contributed_tool_names(&registry).unwrap();
    assert!(names.contains(&"web_search".to_string()));
}

fn provider_with_key(key: &str) -> DefaultWebSearchProviderConfig {
    DefaultWebSearchProviderConfig {
        enabled: true,
        api_key: Some(key.to_string()),
        ..DefaultWebSearchProviderConfig::default()
    }
}

fn contributed_tool_names(registry: &ExtensionRegistry) -> anyhow::Result<Vec<String>> {
    Ok(contributed_tool_specs(registry)?
        .into_iter()
        .map(|spec| spec.name)
        .collect())
}

fn contributed_tool_specs(
    registry: &ExtensionRegistry,
) -> anyhow::Result<Vec<roder_api::tools::ToolSpec>> {
    let mut tools = roder_api::tools::ToolRegistry::default();
    for contributor in &registry.tools {
        contributor.contribute(&mut tools)?;
    }
    Ok(tools.specs())
}

#[test]
fn a_running_registry_switches_providers_without_a_rebuild() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    // What the runtime and the subagent dispatcher hold.
    let mut tools = ToolRegistry::default();
    for contributor in &registry.tools {
        contributor.contribute(&mut tools).unwrap();
    }
    assert!(tools.get("web_search").is_none());

    let mut config = DefaultWebSearchConfig {
        enabled: true,
        provider: Some(WebSearchProviderKind::Tavily),
        tavily: provider_with_key("tavily-key"),
        ..DefaultWebSearchConfig::default()
    };
    apply_web_search_config(&registry, Some(&config)).unwrap();
    let description = tools.get("web_search").unwrap().spec().description;
    assert!(description.contains("tavily"), "{description}");

    #[cfg(feature = "firecrawl-search")]
    {
        config.provider = Some(WebSearchProviderKind::Firecrawl);
        config.firecrawl = provider_with_key("firecrawl-key");
        apply_web_search_config(&registry, Some(&config)).unwrap();
        let description = tools.get("web_search").unwrap().spec().description;
        assert!(description.contains("firecrawl"), "{description}");
    }

    config.provider = Some(WebSearchProviderKind::Tavily);
    config.tavily = DefaultWebSearchProviderConfig::default();
    assert!(apply_web_search_config(&registry, Some(&config)).is_err());
    assert!(tools.get("web_search").is_some(), "a failed switch");

    apply_web_search_config(&registry, None).unwrap();
    assert!(tools.get("web_search").is_none());
}
