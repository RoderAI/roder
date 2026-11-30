use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::provider::AnthropicEngine;

pub struct AnthropicExtension {
    /// Absent keys still register the engine; inference fails at call time.
    api_key: Option<String>,
}

impl AnthropicExtension {
    pub fn new(api_key: Option<String>) -> Self {
        Self { api_key }
    }
}

impl RoderExtension for AnthropicExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-anthropic",
            "Anthropic Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Anthropic Inference Provider")
        .provides(ProvidedService::InferenceEngine("anthropic".to_string()))
        .network_capability("api.anthropic.com")
        .secret_capability("ANTHROPIC_API_KEY")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(AnthropicEngine::new(self.api_key.clone())));
        Ok(())
    }
}
