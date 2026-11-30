use std::sync::Arc;

use roder_api::catalog::PROVIDER_KIMI_CODE;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::provider::{KimiCodeConfig, KimiCodeInferenceEngine, KimiCodeProviderSpec};

pub struct KimiCodeExtension {
    config: KimiCodeConfig,
}

impl KimiCodeExtension {
    pub fn new(config: KimiCodeConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for KimiCodeExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-kimi-code-provider",
            "Kimi Code Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Kimi Code (Moonshot AI) direct subscription inference provider")
        .provides(ProvidedService::InferenceEngine(
            PROVIDER_KIMI_CODE.to_string(),
        ))
        .network_capability("kimi.com")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(KimiCodeInferenceEngine::new(
            self.config.clone(),
            KimiCodeProviderSpec::default(),
        )));
        Ok(())
    }
}
