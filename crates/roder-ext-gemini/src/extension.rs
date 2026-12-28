use crate::engine::{GeminiEngine, KeyLookup};
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use std::sync::Arc;

pub struct GeminiExtension {
    /// Absent keys still register the engine; inference fails at call time.
    api_key: Option<String>,
    key_lookup: Option<KeyLookup>,
}

impl GeminiExtension {
    pub fn new(api_key: Option<String>) -> Self {
        Self {
            api_key,
            key_lookup: None,
        }
    }

    /// See [`GeminiEngine::with_key_lookup`].
    pub fn with_key_lookup(mut self, lookup: KeyLookup) -> Self {
        self.key_lookup = Some(lookup);
        self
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
        let mut engine = GeminiEngine::new(self.api_key.clone());
        if let Some(lookup) = &self.key_lookup {
            engine = engine.with_key_lookup(lookup.clone());
        }
        registry.inference_engine(Arc::new(engine));
        Ok(())
    }
}
