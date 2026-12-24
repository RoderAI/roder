//! Decisions models for Roder, through OpenRouter's Decisions API.

mod provider;
mod wire;

use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

pub use provider::{DEFAULT_BASE_URL, DecisionsConfig, OpenRouterDecisions, PROVIDER_ID};

pub struct DecisionsExtension {
    config: DecisionsConfig,
}

impl DecisionsExtension {
    pub fn new(config: DecisionsConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for DecisionsExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-decisions",
            "Decisions",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Decisions models through OpenRouter")
        .provides(ProvidedService::DecisionProvider(PROVIDER_ID.to_string()))
        .network_capability("openrouter.ai");
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("OPENROUTER_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.decision_provider(Arc::new(OpenRouterDecisions::new(self.config.clone())));
        Ok(())
    }
}

pub fn extension() -> DecisionsExtension {
    DecisionsExtension::new(DecisionsConfig::default())
}
