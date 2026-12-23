use std::path::PathBuf;
#[cfg(feature = "memory")]
use std::sync::Arc;

#[cfg(feature = "memory")]
use roder_api::embeddings::EmbeddingProvider;
use roder_api::extension::{ExtensionRegistry, ExtensionRegistryBuilder};
use roder_ext_git::GitExtension;
use roder_ext_github_review::GithubReviewExtension;

mod codex_oauth;
mod config;
mod context;
#[cfg(feature = "cua")]
mod cua;
mod custom_chat_provider;
pub mod discovery_catalog;
pub mod marketplace;
mod media;
mod providers;
mod review;
mod runners;
mod stores;
mod subagents;
#[cfg(test)]
mod test_config;
mod tools;
mod web_search;
pub mod workflow_import;

#[cfg(test)]
mod custom_provider_capabilities_tests;
#[cfg(test)]
mod tests;

pub use config::{
    CustomInferenceProviderConfig, DefaultNotificationsConfig, DefaultRegistryConfig,
    ExtraExtensions, InferenceProviderSelection, SessionStoreConfig, distribution_extensions,
    distribution_inference_providers, set_distribution_extensions,
    set_distribution_inference_providers,
};
pub use review::github_review_config;
pub use subagents::DefaultSubagentsConfig;
#[cfg(feature = "browser-use")]
pub use tools::browser_use_config;
pub use web_search::{
    DefaultWebSearchConfig, DefaultWebSearchProviderConfig, ResolvedWebSearchConfig,
    apply_web_search_config, resolve_web_search_config, web_search_provider_built_in,
};

pub fn build_default_registry(config: DefaultRegistryConfig) -> anyhow::Result<ExtensionRegistry> {
    let mut builder = ExtensionRegistryBuilder::new();
    #[cfg(feature = "embeddings")]
    let embeddings = media::EmbeddingProviders::from_config(&config);

    providers::install_base_providers(&mut builder)?;
    builder.install(GitExtension)?;
    builder.install(roder_ext_fork_rift::RiftForkExtension::default())?;
    // Registered unconditionally: whether `gh` or a token is usable is decided
    // when a publish is attempted, so an unconfigured install reports a precise
    // error instead of vanishing from `review/publishers/list`.
    builder.install(GithubReviewExtension::new(config.github_review.clone()))?;

    #[cfg(feature = "speech")]
    media::install_speech(&mut builder, &config)?;

    #[cfg(feature = "memory")]
    let memory_embedding_provider: Option<Arc<dyn EmbeddingProvider>> = {
        #[cfg(feature = "embeddings")]
        {
            embeddings.for_memory()
        }
        #[cfg(not(feature = "embeddings"))]
        {
            None
        }
    };

    providers::install_inference_providers(&mut builder, &config)?;
    tools::install_platform_extensions(&mut builder)?;
    runners::install_runners(&mut builder)?;
    tools::install_feature_tools(&mut builder, &config)?;

    web_search::install_web_search(&mut builder, config.web_search.as_ref())?;

    let workspace = config
        .workspace
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    tools::install_builtin_tools(
        &mut builder,
        &workspace,
        config.tool_path_scope,
        config.command_shell,
    )?;
    context::install_context_planner(&mut builder, &workspace);

    if let Some(subagents) = config.subagents {
        subagents::install_subagents(&mut builder, subagents)?;
    }

    let host_data_dir = config.data_dir.is_some();
    let roder_home = match config.data_dir {
        Some(dir) => dir,
        None => stores::roder_home_dir()?,
    };
    if config.code_index {
        context::install_code_index_context_provider(&mut builder, &workspace, &roder_home)?;
    }
    stores::install_session_store(
        &mut builder,
        config.session_store,
        config.thread_dir,
        &roder_home,
    )?;
    stores::install_memory_and_knowledge(
        &mut builder,
        config.memory,
        config.knowledge,
        host_data_dir,
        &roder_home,
        #[cfg(feature = "memory")]
        memory_embedding_provider,
    )?;

    #[cfg(feature = "embeddings")]
    embeddings.install(&mut builder)?;
    #[cfg(feature = "images")]
    media::install_images(&mut builder, config.openai_api_key, config.gemini_api_key)?;

    // Process-hosted extensions: enabled entries fail registry construction
    // loudly when their manifests are missing or invalid (the user asked for
    // them); disabled entries are skipped entirely.
    for entry in &config.process_extensions {
        if !entry.enabled {
            continue;
        }
        let loaded = roder_ext_process_host::load_process_extension(entry.clone(), &workspace)?;
        builder.install(roder_ext_process_host::ProcessHostExtension::new(loaded))?;
    }

    for extension in config.extra_extensions.0 {
        let manifest = extension.manifest();
        if manifest.id == "roder-ext-mcp" {
            builder.grant_capability(
                &manifest.id,
                roder_api::capabilities::CapabilityGrant::new("network.mcp"),
            );
        }
        builder.install(extension)?;
    }

    builder.build()
}
