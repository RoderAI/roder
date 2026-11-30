use crate::engine::GeminiEngine;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use std::sync::Arc;

pub struct GeminiExtension {
    /// Absent keys still register the engine; inference fails at call time.
    api_key: Option<String>,
}

impl GeminiExtension {
    pub fn new(api_key: Option<String>) -> Self {
        Self { api_key }
    }
}

impl RoderExtension for GeminiExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-gemini",
            "Gemini Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Google Gemini Inference Provider")
        .provides(ProvidedService::InferenceEngine("gemini".to_string()))
        .network_capability("api.googleai")
        .secret_capability("GEMINI_API_KEY")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(GeminiEngine::new(self.api_key.clone())));
        Ok(())
    }
}
